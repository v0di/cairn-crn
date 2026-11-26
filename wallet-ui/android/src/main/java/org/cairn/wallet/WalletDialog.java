package org.cairn.wallet;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Color;
import android.graphics.RenderEffect;
import android.graphics.Shader;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.widget.TextView;
import android.graphics.drawable.ColorDrawable;
import android.view.Window;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;

final class WalletDialog {
    final Dialog window;
    final LinearLayout content;
    private final Activity owner;
    private final Ink ink;
    private View blurred;
    TextView unlockStatus;

    WalletDialog(Activity owner,Ink ink,String title,String description) {
        this.owner=owner;
        this.ink=ink;
        window=new Dialog(owner);
        window.requestWindowFeature(Window.FEATURE_NO_TITLE);
        window.setTitle(title);
        window.setCanceledOnTouchOutside(true);
        content=ink.card(22);
        ink.add(content,ink.centered(title,20,ink.p.text(),true),0);
        content.getChildAt(0).setAccessibilityHeading(true);
        if(!description.isEmpty())ink.add(content,ink.centered(description,14,ink.p.quiet(),false),9);
        var scroll=new ScrollView(owner);
        scroll.setFillViewport(true);
        scroll.addView(content);
        window.setContentView(scroll);
        var flags=window.getWindow();
        flags.addFlags(WindowManager.LayoutParams.FLAG_SECURE|WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        flags.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        flags.setDimAmount(.52f);
        flags.setGravity(Gravity.CENTER);
        flags.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
    }

    void action(String label,boolean primary,Runnable handler) {
        ink.add(content,ink.button(label,null,primary,handler),9);
    }

    void protectBackdrop() {
        window.getWindow().setDimAmount(.82f);
        if(Build.VERSION.SDK_INT>=31){
            blurred=owner.findViewById(android.R.id.content);
            if(blurred!=null)blurred.setRenderEffect(RenderEffect.createBlurEffect(ink.dp(16),ink.dp(16),Shader.TileMode.CLAMP));
        }
    }

    void clearBackdrop() {
        if(Build.VERSION.SDK_INT>=31&&blurred!=null)blurred.setRenderEffect(null);
        blurred=null;
    }

    void show(EditText field) {
        if(field!=null)field.requestFocus();
        window.show();
        int width=owner.getWindow().getDecorView().getWidth();
        if(width<=0)width=owner.getResources().getDisplayMetrics().widthPixels;
        window.getWindow().setLayout(Math.min(ink.dp(440),Math.max(ink.dp(200),width-ink.dp(32))),-2);
    }
}
