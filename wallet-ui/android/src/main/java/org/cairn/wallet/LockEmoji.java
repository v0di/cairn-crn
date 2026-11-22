package org.cairn.wallet;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.ImageView;
import java.io.IOException;

final class LockEmoji {
    private final FrameLayout stage;
    private final ImageView image;
    private final Bitmap closed, opened;
    private boolean showingOpen;

    LockEmoji(Ink ui) {
        closed=load(ui,"lock-closed.png");
        opened=load(ui,"lock-open.png");
        stage=new FrameLayout(ui.context);
        stage.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        var circle=new FrameLayout(ui.context);
        circle.setBackground(ui.surface(ui.p.layer(),55,ui.p.line()));
        stage.addView(circle,new FrameLayout.LayoutParams(ui.dp(110),ui.dp(110),Gravity.CENTER));
        image=new ImageView(ui.context);
        image.setScaleType(ImageView.ScaleType.FIT_CENTER);
        image.setImageBitmap(closed);
        circle.addView(image,new FrameLayout.LayoutParams(ui.dp(82),ui.dp(82),Gravity.CENTER));
    }

    View view() { return stage; }

    void setProgress(float progress) {
        float phase=Math.max(0,Math.min(1,progress));
        boolean open=phase>=.5f;
        if(open!=showingOpen) {
            showingOpen=open;
            image.setImageBitmap(open?opened:closed);
        }
        float distance=Math.abs(phase-.5f)*2;
        float smooth=distance*distance*(3-2*distance);
        float scale=1-.11f*(1-smooth);
        image.setScaleX(scale);
        image.setScaleY(scale);
    }

    private static Bitmap load(Ink ui,String file) {
        try(var source=ui.context.getAssets().open(file)) {
            Bitmap bitmap=BitmapFactory.decodeStream(source);
            if(bitmap==null)throw new IOException("emoji");
            return bitmap;
        } catch(IOException error) {
            throw new IllegalStateException("lock-emoji-asset",error);
        }
    }
}
