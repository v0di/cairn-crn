package org.cairn.wallet;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Bitmap;
import android.graphics.Canvas;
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
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;

final class WalletDialog {
    final Dialog window;
    final LinearLayout content;
    private final Activity owner;
    private final Ink ink;
    private View blurred;
    private ImageView fallback;
    private View notice;
    boolean privacyBackdrop;
    TextView unlockStatus;
    private TextView details;

    WalletDialog(Activity owner,Ink ink,String title,String description) {
        this.owner=owner;
        this.ink=ink;
        window=new Dialog(owner);
        window.requestWindowFeature(Window.FEATURE_NO_TITLE);
        window.setTitle(title);
        window.setCanceledOnTouchOutside(true);
        content=ink.card(22);
        boolean walletPrompt=title.equals("Unlock wallet")||title.equals("Wallet locked");
        if(walletPrompt){
            var identity=ink.row();
            identity.setGravity(Gravity.CENTER);
            identity.addView(ink.mark(),new LinearLayout.LayoutParams(ink.dp(54),ink.dp(42)));
            ink.add(content,identity,0);
        }
        var heading=ink.sectionTitle(title,25);
        heading.setGravity(Gravity.CENTER);
        ink.add(content,heading,walletPrompt?10:0);
        if(!description.isEmpty()){
            details=ink.centered(description,14,ink.p.quiet(),false);
            ink.add(content,details,9);
        }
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

    void updateDetails(String text){
        if(details!=null&&!text.contentEquals(details.getText()))details.setText(text);
    }

    void action(String label,boolean primary,Runnable handler) {
        ink.add(content,ink.button(label,null,primary,handler),9);
    }

    void notice(String text, WalletPane.NoticeTone tone) {
        clearNotice();
        var panel=ink.card(12);
        ink.add(panel,ink.signal(text,tone==WalletPane.NoticeTone.ERROR?ink.p.red():ink.p.green(),13),0);
        panel.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE);
        var placement=new FrameLayout.LayoutParams(-1,-2,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);
        placement.setMargins(ink.dp(10),0,ink.dp(10),ink.dp(10));
        window.addContentView(panel,placement);
        notice=panel;
    }

    void clearNotice(){
        if(notice!=null&&notice.getParent() instanceof FrameLayout parent)parent.removeView(notice);
        notice=null;
    }

    void protectBackdrop() {
        privacyBackdrop=true;
        window.getWindow().setDimAmount(ink.dark?.46f:.32f);
        clearBackdrop();
        blurred=owner.findViewById(android.R.id.content);
        if(blurred==null)return;
        if(Build.VERSION.SDK_INT>=31){
            blurred.setRenderEffect(RenderEffect.createBlurEffect(ink.dp(13),ink.dp(13),Shader.TileMode.CLAMP));
        }else if(blurred instanceof FrameLayout frame&&frame.getWidth()>0&&frame.getHeight()>0){
            int width=frame.getWidth(),height=frame.getHeight();
            int step=ink.dp(11);
            var sample=Bitmap.createBitmap(Math.max(1,width/step),Math.max(1,height/step),Bitmap.Config.ARGB_8888);
            var snapshot=new Canvas(sample);
            snapshot.scale((float)sample.getWidth()/width,(float)sample.getHeight()/height);
            // The activity has already cleared wallet values before either prompt.
            frame.draw(snapshot);
            fallback=new ImageView(owner);
            fallback.setImageBitmap(sample);
            fallback.setScaleType(ImageView.ScaleType.FIT_XY);
            fallback.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            frame.addView(fallback,new FrameLayout.LayoutParams(-1,-1));
        }
    }

    void clearBackdrop() {
        if(Build.VERSION.SDK_INT>=31&&blurred!=null)blurred.setRenderEffect(null);
        if(fallback!=null&&fallback.getParent() instanceof FrameLayout parent)parent.removeView(fallback);
        fallback=null;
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
