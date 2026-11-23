package org.cairn.wallet;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.InputType;
import android.text.method.PasswordTransformationMethod;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.IOException;

final class Ink {
    enum Glyph { GRID, LIST, WALLET, NETWORK, GEAR, SEND, RECEIVE, SCAN, BELL, EYE, CLOSED_EYE, LOCK, CHEVRON, CHECK, COPY, BACK, ARROW }
    record Palette(int canvas,int paper,int layer,int text,int quiet,int line,int teal,int action,int actionText,int selected,int green,int amber,int red,
                   int balanceStart,int balanceEnd,int balanceInk,int balanceQuiet,int balanceRule) {}

    private static Palette palette(boolean dark) {
        return dark
            ? new Palette(0xff101322,0xff181d30,0xff20263c,0xfff0f3fa,0xffa6b0c7,0xff333d57,0xff76ded0,0xff76ded0,0xff102d30,0xff203842,0xff8bd8ac,0xfff4cc55,0xffffa6ad,
                0xff252956,0xff23434f,0xfff1f5fc,0xffc5d3e8,0xff647391)
            : new Palette(0xfff2f4f8,0xffffffff,0xffe9edf4,0xff151a2d,0xff505c73,0xffd7deea,0xff0b6b63,0xff0b6b63,0xffffffff,0xffe2f1ee,0xff177544,0xffc38b12,0xffa53343,
                0xffe4ebfa,0xffdbefef,0xff172340,0xff425571,0xffb1c2d7);
    }

    final Context context;
    final Palette p;
    final boolean dark;
    private final Typeface regular, semibold;
    private final Bitmap mountain;

    Ink(Context context, boolean dark) {
        this.context=context; this.dark=dark; p=palette(dark);
        regular=Typeface.createFromAsset(context.getAssets(),"Inter-Regular.ttf");
        semibold=Typeface.createFromAsset(context.getAssets(),"Inter-SemiBold.ttf");
        try(var stream=context.getAssets().open("cairn-mark.png")) {
            mountain=BitmapFactory.decodeStream(stream);
        }catch(IOException error){throw new IllegalStateException("brand-asset",error);}
    }

    int dp(float value){return Math.round(context.getResources().getDisplayMetrics().density*value);}
    LinearLayout column(){var view=new LinearLayout(context);view.setOrientation(LinearLayout.VERTICAL);return view;}
    LinearLayout row(){var view=new LinearLayout(context);view.setOrientation(LinearLayout.HORIZONTAL);view.setGravity(Gravity.CENTER_VERTICAL);return view;}
    TextView label(String value,float size,int color,boolean strong){
        var text=new TextView(context);
        text.setText(value);text.setTextSize(size);text.setTextColor(color);text.setTypeface(strong?semibold:regular);
        text.setIncludeFontPadding(false);
        return text;
    }
    TextView figures(String value,float size,int color,boolean strong) {
        var text=label(value,size,color,strong);
        text.setFontFeatureSettings("'tnum'");
        return text;
    }
    LinearLayout signal(String value,int color,float size) {
        var row=row();
        var dot=new View(context);
        dot.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        dot.setBackground(surface(color,10,0));
        var spot=new LinearLayout.LayoutParams(dp(7),dp(7));
        spot.setMarginEnd(dp(7));row.addView(dot,spot);
        var title=label(value,size,p.text,false);
        row.addView(title,new LinearLayout.LayoutParams(-2,-2));
        return row;
    }
    TextView centered(String value,float size,int color,boolean strong) {
        var label=label(value,size,color,strong);
        label.setGravity(Gravity.CENTER);
        return label;
    }
    private StateListDrawable inputSurface(int fill) {
        var states=new StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},surface(fill,8,p.teal));
        states.addState(new int[]{},surface(fill,8,p.line));
        return states;
    }
    EditText field(String name,String hint,int inputType) {
        var field=new EditText(context);
        field.setInputType(inputType);
        field.setTextSize(15);
        field.setTypeface(regular);
        field.setTextColor(p.text);
        field.setHintTextColor(p.quiet);
        field.setHint(hint);
        field.setContentDescription(name);
        field.setSaveEnabled(false);
        field.setMinimumHeight(dp(46));
        field.setBackground(inputSurface(p.canvas));
        field.setPaddingRelative(dp(11),dp(9),dp(11),dp(9));
        return field;
    }
    EditText password(LinearLayout parent,String name,boolean center) {
        add(parent,center?centered(name,13,p.text,true):label(name,13,p.text,true),13);
        var field=field(name,"Enter your password",InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        field.setSingleLine(true);
        field.setTransformationMethod(PasswordTransformationMethod.getInstance());
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        field.setImeOptions(EditorInfo.IME_ACTION_GO|EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        field.setGravity(center?Gravity.CENTER:Gravity.START|Gravity.CENTER_VERTICAL);
        field.setPaddingRelative(dp(center?46:11),dp(10),dp(46),dp(10));
        var surface=new FrameLayout(context);
        surface.addView(field,new FrameLayout.LayoutParams(-1,-2));
        var eye=new FrameLayout(context);
        var iconSize=new FrameLayout.LayoutParams(dp(20),dp(20),Gravity.CENTER);
        eye.addView(icon(Glyph.EYE,p.text),iconSize);
        clickable(eye,"Show password",Color.TRANSPARENT,0,()->{
            boolean showing=field.getTransformationMethod()!=null;
            int start=field.getSelectionStart(),end=field.getSelectionEnd();
            field.setTransformationMethod(showing?null:PasswordTransformationMethod.getInstance());
            if(start>=0&&end>=0)field.setSelection(start,end);
            eye.removeAllViews();
            eye.addView(icon(showing?Glyph.CLOSED_EYE:Glyph.EYE,p.text),iconSize);
            eye.setContentDescription(showing?"Hide password":"Show password");
        });
        surface.addView(eye,new FrameLayout.LayoutParams(dp(44),dp(44),Gravity.END|Gravity.CENTER_VERTICAL));
        add(parent,surface,7);
        return field;
    }
    TextView identifier(String value) {
        var text=label(value,13,p.text,false);
        text.setTypeface(Typeface.MONOSPACE);
        text.setTextIsSelectable(true);
        return text;
    }
    GradientDrawable surface(int color,float radius,int border) {
        var shape=new GradientDrawable();shape.setColor(color);shape.setCornerRadius(dp(radius));
        if(border!=0)shape.setStroke(dp(1),border);
        return shape;
    }
    LinearLayout card(int inset){
        var panel=column();panel.setPadding(dp(inset),dp(inset),dp(inset),dp(inset));
        panel.setBackground(surface(p.paper,12,p.line));return panel;
    }
    void add(LinearLayout parent,View child,int topDp){
        var position=new LinearLayout.LayoutParams(-1,-2);position.topMargin=dp(topDp);parent.addView(child,position);
    }
    void expand(LinearLayout row,View child){
        row.addView(child,new LinearLayout.LayoutParams(0,-2,1));
    }
    void rule(LinearLayout parent,int margin){
        var divider=new View(context);divider.setBackgroundColor(p.line);
        var size=new LinearLayout.LayoutParams(-1,dp(1));size.topMargin=dp(margin);size.bottomMargin=dp(margin);
        parent.addView(divider,size);
    }
    View mark(){
        var image=new ImageView(context);
        image.setImageBitmap(mountain);
        image.setScaleType(ImageView.ScaleType.FIT_CENTER);image.setPadding(dp(4),dp(4),dp(4),dp(4));
        image.setBackground(surface(0xffeff4fd,8,0));
        image.setContentDescription("CAIRN mountain");
        return image;
    }
    View icon(Glyph glyph,int color){return new Outline(context,glyph,color);}
    View iconButton(Glyph glyph,String title,Runnable handler){
        var frame=new FrameLayout(context);
        frame.setMinimumWidth(dp(44));frame.setMinimumHeight(dp(44));
        var size=new FrameLayout.LayoutParams(dp(22),dp(22),Gravity.CENTER);
        frame.addView(icon(glyph,p.text),size);
        clickable(frame,title,p.paper,p.line,handler);
        return frame;
    }
    LinearLayout button(String title,Glyph glyph,boolean primary,Runnable action){
        var control=row();control.setGravity(Gravity.CENTER);control.setMinimumHeight(dp(46));
        control.setPadding(dp(8),dp(9),dp(8),dp(9));
        int foreground=primary?p.actionText:p.text;
        if(glyph!=null){
            var geometry=new LinearLayout.LayoutParams(dp(19),dp(19));
            geometry.setMarginEnd(dp(6));control.addView(icon(glyph,foreground),geometry);
        }
        var titleView=centered(title,13,foreground,true);
        control.addView(titleView,new LinearLayout.LayoutParams(-2,-2));
        clickable(control,title,primary?p.action:p.paper,primary?0:p.line,action);
        return control;
    }
    void clickable(View view,String title,int color,int border,Runnable handler){
        view.setContentDescription(title);view.setFocusable(true);view.setClickable(true);
        view.setBackground(new RippleDrawable(ColorStateList.valueOf(dark?0x4476ded0:0x330b6b63),surface(color,8,border),surface(Color.WHITE,8,0)));
        view.setOnClickListener(ignored->handler.run());
    }
    View gradientContour(){
        return new View(context){
            private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
            private final Path trail=new Path();
            private Shader shade;
            @Override protected void onSizeChanged(int w,int h,int oldW,int oldH){
                if(w>0 && h>0)shade=new LinearGradient(0,0,w,h/3f,p.balanceStart,p.balanceEnd,Shader.TileMode.CLAMP);
                trail.reset();
                trail.moveTo(w-dp(63),dp(5));trail.lineTo(w-dp(33),h*.29f);
                trail.lineTo(w-dp(51),h*.48f);trail.lineTo(w-dp(15),h*.71f);trail.lineTo(w-dp(35),h*.89f);
            }
            @Override protected void onDraw(Canvas c){
                paint.setStyle(Paint.Style.FILL);
                paint.setShader(shade);
                c.drawRoundRect(0,0,getWidth(),getHeight(),dp(12),dp(12),paint);
                paint.setShader(null);paint.setStrokeWidth(dp(1));paint.setColor((p.balanceRule & 0x00ffffff) | 0x73000000);paint.setStyle(Paint.Style.STROKE);
                c.drawPath(trail,paint);
            }
        };
    }
}

final class Outline extends View {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path path=new Path();
    private final Ink.Glyph glyph;
    public Outline(Context owner){this(owner,Ink.Glyph.GRID,Color.BLACK);}
    Outline(Context owner,Ink.Glyph glyph,int color){
        super(owner);this.glyph=glyph;
        paint.setColor(color);paint.setStyle(Paint.Style.STROKE);paint.setStrokeWidth(1.6f);
        paint.setStrokeJoin(Paint.Join.ROUND);paint.setStrokeCap(Paint.Cap.ROUND);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    private void line(Canvas c,float...points){
        path.reset();path.moveTo(points[0],points[1]);for(int i=2;i<points.length;i+=2)path.lineTo(points[i],points[i+1]);c.drawPath(path,paint);
    }
    private void rect(Canvas c,float x,float y,float a,float b){c.drawRoundRect(x,y,a,b,1.5f,1.5f,paint);}
    private void circle(Canvas c,float x,float y,float r){c.drawCircle(x,y,r,paint);}
    @Override protected void onDraw(Canvas canvas){
        int width=getWidth()-getPaddingLeft()-getPaddingRight();
        int height=getHeight()-getPaddingTop()-getPaddingBottom();
        float size=Math.min(width,height);
        if(size<=0)return;
        canvas.save();
        canvas.translate(getPaddingLeft()+(width-size)/2f,getPaddingTop()+(height-size)/2f);
        canvas.scale(size/24,size/24);
        switch(glyph){
            case GRID->{rect(canvas,3,3,10,10);rect(canvas,14,3,21,10);rect(canvas,3,14,10,21);rect(canvas,14,14,21,21);}
            case LIST->{rect(canvas,4,3,20,21);line(canvas,8,8,16,8);line(canvas,8,12,16,12);line(canvas,8,16,14,16);}
            case WALLET->{rect(canvas,3,6,21,20);line(canvas,5,6,5,4,17,4);rect(canvas,14,10,21,16);circle(canvas,17,13,.5f);}
            case NETWORK->{line(canvas,11,8,7,15);line(canvas,13,8,17,15);line(canvas,9,18,15,18);circle(canvas,12,5,3);circle(canvas,6,18,3);circle(canvas,18,18,3);}
            case GEAR->{line(canvas,9,3,15,3,16,6,19,6,21,10,19,12,21,14,19,18,16,18,15,21,9,21,8,18,5,18,3,14,5,12,3,10,5,6,8,6,9,3);circle(canvas,12,12,3);}
            case SEND->{line(canvas,5,19,19,5);line(canvas,10,5,19,5,19,14);}
            case RECEIVE->{line(canvas,19,5,5,19);line(canvas,14,19,5,19,5,10);}
            case SCAN->{line(canvas,3,8,3,3,8,3);line(canvas,16,3,21,3,21,8);line(canvas,21,16,21,21,16,21);line(canvas,8,21,3,21,3,16);line(canvas,7,12,17,12);}
            case BELL->{line(canvas,5,17,7,13,7,7,9,4,15,4,17,7,17,13,19,17,5,17);line(canvas,10,20,14,20);}
            case EYE,CLOSED_EYE->{line(canvas,2,12,6,8,9,6,15,6,18,8,22,12,18,16,15,18,9,18,6,16,2,12);circle(canvas,12,12,2.8f);if(glyph==Ink.Glyph.CLOSED_EYE)line(canvas,3,21,21,3);}
            case LOCK->{rect(canvas,5,10,19,21);line(canvas,8,10,8,6,10,3,14,3,16,6,16,10);line(canvas,12,14,12,17);}
            case CHEVRON->line(canvas,6,9,12,15,18,9);
            case CHECK->line(canvas,5,12,10,17,20,7);
            case COPY->{rect(canvas,8,8,20,21);line(canvas,5,16,4,16,4,3,16,3,16,5);}
            case BACK->{line(canvas,20,12,4,12);line(canvas,10,6,4,12,10,18);}
            case ARROW->{line(canvas,4,12,20,12);line(canvas,14,6,20,12,14,18);}
        }
        canvas.restore();
    }
}
