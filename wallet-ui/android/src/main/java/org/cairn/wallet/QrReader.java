package org.cairn.wallet;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.util.Size;
import androidx.camera.core.Camera;
import androidx.camera.core.CameraSelector;
import androidx.camera.core.ImageAnalysis;
import androidx.camera.core.ImageProxy;
import androidx.camera.core.Preview;
import androidx.camera.core.resolutionselector.ResolutionSelector;
import androidx.camera.core.resolutionselector.ResolutionStrategy;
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
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.util.EnumMap;
import java.util.List;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Consumer;

final class QrReader implements AutoCloseable {
    static final int IMAGE_SIDE=2048;
    private final AtomicBoolean delivered=new AtomicBoolean();
    private final ExecutorService analysis=Executors.newSingleThreadExecutor();
    private ProcessCameraProvider provider;
    private Preview preview;
    private ImageAnalysis decoder;
    private Camera camera;
    private boolean torch, closed;
    // Accessed only by the single decoder worker.
    private byte[] luminance;
    private MultiFormatReader frameReader;

    void bind(Context context,LifecycleOwner owner,PreviewView surface,Consumer<String> accepted,Runnable ready,Runnable failed){
        var callback=ContextCompat.getMainExecutor(context);
        var available=ProcessCameraProvider.getInstance(context);
        available.addListener(()->{
            if(closed)return;
            try{
                provider=available.get();
                preview=new Preview.Builder().build();
                preview.setSurfaceProvider(surface.getSurfaceProvider());
                var resolution=new ResolutionSelector.Builder().setResolutionStrategy(
                    new ResolutionStrategy(new Size(960,720),ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER)).build();
                decoder=new ImageAnalysis.Builder().setResolutionSelector(resolution)
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build();
                decoder.setAnalyzer(analysis,frame->{
                    try(frame){
                        if(delivered.get())return;
                        String code=readFrame(frame);
                        if(code!=null && delivered.compareAndSet(false,true))callback.execute(()->{if(!closed)accepted.accept(code);});
                    }catch(RuntimeException ignored){ }
                });
                camera=provider.bindToLifecycle(owner,CameraSelector.DEFAULT_BACK_CAMERA,preview,decoder);
                ready.run();
            }catch(Exception error){failed.run();}
        },callback);
    }

    boolean canTorch(){return camera!=null && camera.getCameraInfo().hasFlashUnit();}
    void toggleTorch(){if(canTorch()){torch=!torch;camera.getCameraControl().enableTorch(torch);}}

    @Override public void close(){
        if(closed)return;
        closed=true;
        try{
            if(decoder!=null)decoder.clearAnalyzer();
            if(provider!=null && preview!=null && decoder!=null)provider.unbind(preview,decoder);
        }finally{
            analysis.shutdownNow();
        }
    }

    private static MultiFormatReader reader(){
        var hints=new EnumMap<DecodeHintType,Object>(DecodeHintType.class);
        hints.put(DecodeHintType.POSSIBLE_FORMATS,List.of(BarcodeFormat.QR_CODE));
        var reader=new MultiFormatReader();reader.setHints(hints);return reader;
    }

    private String readFrame(ImageProxy proxy){
        int w=proxy.getWidth(),h=proxy.getHeight();
        if(w<=0 || h<=0 || w>1600 || h>1600 || proxy.getPlanes().length==0)return null;
        var plane=proxy.getPlanes()[0];var bytes=plane.getBuffer().duplicate();
        int start=bytes.position(),row=plane.getRowStride(),pixel=plane.getPixelStride();
        if(row<=0 || pixel<=0 || (long)(h-1)*row+(long)(w-1)*pixel>=bytes.remaining())return null;
        int size=w*h;
        if(luminance==null||luminance.length<size)luminance=new byte[size];
        byte[] color=luminance;
        if(pixel==1){
            for(int y=0;y<h;y++){bytes.position(start+y*row);bytes.get(color,y*w,w);}
        }else{
            for(int y=0;y<h;y++)for(int x=0;x<w;x++)color[y*w+x]=bytes.get(start+y*row+x*pixel);
        }
        if(frameReader==null)frameReader=reader();
        try{
            var image=new PlanarYUVLuminanceSource(color,w,h,0,0,w,h,false);
            return accepted(frameReader.decodeWithState(new BinaryBitmap(new HybridBinarizer(image))).getText());
        }catch(com.google.zxing.NotFoundException unreadable){return null;}
        finally{frameReader.reset();}
    }

    static String image(Context context,Uri file) throws IOException{
        var resolver=context.getContentResolver();
        File cache=File.createTempFile("qr-",".image",context.getCacheDir());
        try {
            try(InputStream source=resolver.openInputStream(file); var target=new java.io.FileOutputStream(cache)){
                if(source==null)throw new IOException("qr-image");
                byte[] buffer=new byte[8192];int used=0;
                for(int n;(n=source.read(buffer))>=0;){
                    if(n==0 || (used+=n)>12*1024*1024)throw new IOException("qr-size");
                    target.write(buffer,0,n);
                }
            }
            var options=new BitmapFactory.Options();options.inJustDecodeBounds=true;
            BitmapFactory.decodeFile(cache.getAbsolutePath(),options);
            if(options.outWidth<=0||options.outHeight<=0||options.outWidth>IMAGE_SIDE||options.outHeight>IMAGE_SIDE)throw new IOException("qr-size");
            options.inJustDecodeBounds=false;
            Bitmap bitmap=BitmapFactory.decodeFile(cache.getAbsolutePath(),options);
            if(bitmap==null)throw new IOException("qr-image");
            try {
                int w=bitmap.getWidth(),h=bitmap.getHeight();
                if(w>IMAGE_SIDE || h>IMAGE_SIDE)throw new IOException("qr-size");
                int[] pixels=new int[w*h];bitmap.getPixels(pixels,0,w,0,0,w,h);
                var image=new RGBLuminanceSource(w,h,pixels);
                var result=reader().decodeWithState(new BinaryBitmap(new HybridBinarizer(image)));
                String value=accepted(result.getText());
                if(value==null)throw new IOException("qr-payload");
                return value;
            }catch(com.google.zxing.NotFoundException error){throw new IOException("qr-empty");}
            finally{bitmap.recycle();}
        }finally{
            java.nio.file.Files.deleteIfExists(cache.toPath());
        }
    }

    private static String accepted(String value){
        return value==null || value.isBlank() || value.length()>2400 || value.codePoints().anyMatch(Character::isISOControl)?null:value;
    }
}
