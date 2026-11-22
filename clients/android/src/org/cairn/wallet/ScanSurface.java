package org.cairn.wallet;

import android.content.ContentResolver;
import android.content.Context;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.net.Uri;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import androidx.camera.core.CameraSelector;
import androidx.camera.core.ImageAnalysis;
import androidx.camera.core.ImageProxy;
import androidx.camera.core.Preview;
import androidx.camera.lifecycle.ProcessCameraProvider;
import androidx.camera.view.PreviewView;
import androidx.core.content.ContextCompat;
import androidx.lifecycle.LifecycleOwner;
import com.google.zxing.BarcodeFormat;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.MultiFormatReader;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.common.HybridBinarizer;
import java.io.InputStream;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Consumer;

final class ScanSurface extends FrameLayout {
    enum Mode { PAYMENT, NODE }

    private static final Map<DecodeHintType,Object> HINTS = Map.of(
            DecodeHintType.POSSIBLE_FORMATS,List.of(BarcodeFormat.QR_CODE),
            DecodeHintType.TRY_HARDER,Boolean.TRUE);
    private final LifecycleOwner owner;
    private final PreviewView viewport;
    private final AtomicBoolean used = new AtomicBoolean();
    private final ExecutorService imaging = Executors.newSingleThreadExecutor();
    private final Consumer<String> decoded;
    private final Consumer<String> failed;
    private ProcessCameraProvider provider;
    private Preview preview;
    private ImageAnalysis analysis;

    public ScanSurface(Context context) {
        this(context, context instanceof LifecycleOwner lifecycle ? lifecycle : null,
                new Surface(context, true), Mode.PAYMENT, value -> { }, problem -> { });
    }

    ScanSurface(Context context, LifecycleOwner owner, Surface skin, Mode mode, Consumer<String> decoded,
                Consumer<String> failed) {
        super(context);
        this.owner = owner;
        this.decoded = decoded;
        this.failed = failed;
        viewport = new PreviewView(context);
        viewport.setImplementationMode(PreviewView.ImplementationMode.COMPATIBLE);
        viewport.setScaleType(PreviewView.ScaleType.FIT_CENTER);
        viewport.setContentDescription(mode == Mode.NODE ? "Node invitation camera" : "Payment address camera");
        addView(viewport,new LayoutParams(-1,-1));
        addView(new FrameGuide(context, skin.p.accent()),new LayoutParams(-1,-1));
    }

    @Override protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        if (owner == null) return;
        var future = ProcessCameraProvider.getInstance(getContext());
        future.addListener(() -> {
            if (!isAttachedToWindow() || imaging.isShutdown()) return;
            try {
                provider=future.get();
                preview=new Preview.Builder().build();
                preview.setSurfaceProvider(viewport.getSurfaceProvider());
                analysis=new ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_YUV_420_888).build();
                analysis.setAnalyzer(imaging,this::parse);
                var camera=provider.bindToLifecycle(owner,CameraSelector.DEFAULT_BACK_CAMERA,preview,analysis);
                if(camera.getCameraInfo().hasFlashUnit()){
                    var skin=new Surface(getContext(),true);
                    var torch=skin.action("Torch",Surface.Role.SECONDARY,()->{ });
                    torch.setOnClickListener(view -> {
                        boolean enabled=!view.isSelected();
                        camera.getCameraControl().enableTorch(enabled);
                        view.setSelected(enabled);
                        torch.setText(enabled?"Torch on":"Torch");
                    });
                    LayoutParams corner=new LayoutParams(-2,skin.dp(48),Gravity.BOTTOM|Gravity.END);
                    corner.setMargins(skin.dp(6),0,skin.dp(8),skin.dp(8));
                    addView(torch,corner);
                }
            } catch(Exception error) { failed.accept("The camera could not start. Import a QR image or paste the decoded value."); }
        },ContextCompat.getMainExecutor(getContext()));
    }

    @Override protected void onDetachedFromWindow() {
        if(analysis!=null)analysis.clearAnalyzer();
        if(provider!=null && preview!=null && analysis!=null)provider.unbind(preview,analysis);
        imaging.shutdown();
        super.onDetachedFromWindow();
    }

    private void parse(ImageProxy image){
        try{
            if(used.get()) return;
            var plane=image.getPlanes()[0];
            var pixels=plane.getBuffer();
            int width=image.getWidth();
            int height=image.getHeight();
            if(width<=0||height<=0||(long)width*height>4_194_304)return;
            int stride=plane.getRowStride(), step=plane.getPixelStride();
            int basis=pixels.position();
            long last=(long)basis+(long)(height-1)*stride+(long)(width-1)*step;
            if(last>=pixels.limit()||step<=0||stride<=0)return;
            byte[] luminance=new byte[width*height];
            for(int y=0;y<height;y++)for(int x=0;x<width;x++)luminance[y*width+x]=pixels.get(basis+y*stride+x*step);
            var source=new PlanarYUVLuminanceSource(luminance,width,height,0,0,width,height,false);
            String result=new MultiFormatReader().decode(new BinaryBitmap(new HybridBinarizer(source)),HINTS).getText();
            if(result.length()<=2400 && used.compareAndSet(false,true))post(()->{if(isAttachedToWindow())decoded.accept(result);});
        }catch(com.google.zxing.ReaderException ignored){}
        finally{image.close();}
    }

    static String readImage(ContentResolver resolver,Uri uri) throws Exception {
        var dimensions=new BitmapFactory.Options();
        dimensions.inJustDecodeBounds=true;
        try(InputStream input=resolver.openInputStream(uri)){
            if(input==null)throw new IllegalArgumentException("qr-image");
            BitmapFactory.decodeStream(input,null,dimensions);
        }
        if(dimensions.outWidth<=0||dimensions.outHeight<=0||dimensions.outWidth>20000||dimensions.outHeight>20000)
            throw new IllegalArgumentException("qr-image-size");
        var options=new BitmapFactory.Options();
        options.inSampleSize=1;
        while(dimensions.outWidth/options.inSampleSize>2048||dimensions.outHeight/options.inSampleSize>2048)options.inSampleSize*=2;
        try(InputStream input=resolver.openInputStream(uri)){
            if(input==null)throw new IllegalArgumentException("qr-image");
            var bitmap=BitmapFactory.decodeStream(input,null,options);
            if(bitmap==null)throw new IllegalArgumentException("qr-image");
            try{
                int width=bitmap.getWidth(),height=bitmap.getHeight();
                if((long)width*height>4_194_304)throw new IllegalArgumentException("qr-image-size");
                int[] pixels=new int[width*height];
                bitmap.getPixels(pixels,0,width,0,0,width,height);
                try{
                    String code=new MultiFormatReader().decode(new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(width,height,pixels))),HINTS).getText();
                    if(code.length()>2400)throw new IllegalArgumentException("qr-image-size");
                    return code;
                }catch(com.google.zxing.ReaderException missing){throw new IllegalArgumentException("qr-image-no-code");}
            }finally{bitmap.recycle();}
        }
    }

    private static final class FrameGuide extends View {
        private final Paint ink=new Paint(Paint.ANTI_ALIAS_FLAG);
        public FrameGuide(Context context){ this(context, new Surface(context,true).p.accent()); }
        FrameGuide(Context context,int color){
            super(context);
            ink.setColor(color);
            ink.setStrokeWidth(6);
            ink.setStyle(Paint.Style.STROKE);
            setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        }
        @Override protected void onDraw(Canvas canvas){
            super.onDraw(canvas);
            float size=Math.min(getWidth(),getHeight())*0.61f;
            float x=(getWidth()-size)/2,y=(getHeight()-size)/2;
            canvas.drawRoundRect(x,y,x+size,y+size,20,20,ink);
        }
    }
}
