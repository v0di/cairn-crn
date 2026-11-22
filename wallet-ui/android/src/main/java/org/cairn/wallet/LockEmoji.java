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
    private final ImageView key;
    private final Bitmap closed, opened;
    private final float density, lockSize, keySize, lift;
    private boolean showingOpen;

    LockEmoji(Ink ui) {
        closed=load(ui,"lock-closed.png");
        opened=load(ui,"lock-open.png");
        density=ui.context.getResources().getDisplayMetrics().density;
        lift=16*density;
        lockSize=ui.dp(82);
        keySize=ui.dp(42);
        stage=new FrameLayout(ui.context);
        stage.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        var circle=new FrameLayout(ui.context);
        circle.setBackground(ui.surface(ui.p.layer(),55,ui.p.line()));
        circle.setTranslationY(-lift);
        stage.addView(circle,new FrameLayout.LayoutParams(ui.dp(110),ui.dp(110),Gravity.CENTER));
        key=new ImageView(ui.context);
        key.setScaleType(ImageView.ScaleType.FIT_CENTER);
        key.setImageBitmap(load(ui,"lock-key.png"));
        key.setPivotX(keySize*.140625f);
        key.setPivotY(keySize*.859375f);
        key.setTranslationX(keySize/2-key.getPivotX());
        key.setAlpha(0f);
        stage.addView(key,new FrameLayout.LayoutParams((int)keySize,(int)keySize,Gravity.CENTER));
        image=new ImageView(ui.context);
        image.setScaleType(ImageView.ScaleType.FIT_CENTER);
        image.setImageBitmap(closed);
        image.setTranslationY(-lift);
        stage.addView(image,new FrameLayout.LayoutParams((int)lockSize,(int)lockSize,Gravity.CENTER));
    }

    View view() { return stage; }

    void setProgress(float progress,boolean opening) {
        float phase=Math.max(0,Math.min(1,progress));
        boolean open=(phase>=.64f)==opening;
        if(open!=showingOpen) {
            showingOpen=open;
            image.setImageBitmap(open?opened:closed);
        }
        float scale=1-.07f*(1-ease(Math.abs(phase-.64f)/.15f));
        image.setScaleX(scale);
        image.setScaleY(scale);
        float insertion=ease(phase/.42f)*(1-ease((phase-.74f)/.26f));
        float twist=ease((phase-.43f)/.21f);
        key.setRotation(135+(opening?25:-25)*twist);
        // Rotate around the tip and paint it behind the lock as it passes the bottom edge.
        float tipY=-lift+lockSize*scale*.4375f+density*(28-34*insertion);
        key.setTranslationY(tipY+keySize/2-key.getPivotY());
        key.setAlpha(ease(phase/.14f)*(1-ease((phase-.84f)/.16f)));
    }

    private static float ease(float value) {
        float t=Math.max(0,Math.min(1,value));
        return t*t*(3-2*t);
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
