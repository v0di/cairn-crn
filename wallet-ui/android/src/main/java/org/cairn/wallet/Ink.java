package org.cairn.wallet;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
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
    enum Glyph { GRID, LIST, WALLET, NETWORK, GEAR, SEND, RECEIVE, SCAN, EYE, CLOSED_EYE, LOCK, CHEVRON, CHECK, COPY, BACK, ARROW }
    record Palette(int canvas,int paper,int layer,int text,int quiet,int line,int teal,int action,int actionText,int selected,int green,int amber,int red,
                   int balanceFill,int balanceInk,int balanceQuiet,int balanceRule) {}

    private static Palette palette(boolean dark) {
        return dark
            ? new Palette(0xff1c1b25,0xff262431,0xff312e3f,0xfff4eff9,0xffc1b9d1,0xff484358,0xffb9e4d4,0xffb9e4d4,0xff192e28,0xff35463f,0xffa4dbb5,0xfff2d39c,0xffffb4c0,
                0xff35314b,0xfff4eff9,0xffc1b9d1,0xff635974)
            : new Palette(0xfff5f2f8,0xfffffcff,0xffefebf5,0xff29253b,0xff595169,0xffdcd5e8,0xff2e6c60,0xffcbe8dd,0xff1b3c33,0xffe0eee8,0xff267049,0xff805719,0xffa33e55,
                0xffe8e2f5,0xff29253b,0xff595169,0xffc6bbd9);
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
        states.addState(new int[]{android.R.attr.state_focused},surface(fill,0,p.teal));
        states.addState(new int[]{},surface(fill,0,p.line));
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
        field.setGravity(Gravity.CENTER);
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
    View icon(Glyph glyph,int color){return new SolidIcon(context,glyph,color);}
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
        view.setBackground(new RippleDrawable(ColorStateList.valueOf(dark?0x44b9e4d4:0x332e6c60),surface(color,0,border),surface(Color.WHITE,0,0)));
        view.setOnClickListener(ignored->handler.run());
    }
}

final class SolidIcon extends View {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path silhouette=new Path();

    public SolidIcon(Context owner){this(owner,Ink.Glyph.GRID,Color.BLACK);}
    SolidIcon(Context owner,Ink.Glyph glyph,int color){
        super(owner);
        paint.setColor(color);
        buildShape(glyph);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    private void polygon(float...points){
        silhouette.moveTo(points[0],points[1]);
        for(int i=2;i<points.length;i+=2)silhouette.lineTo(points[i],points[i+1]);
        silhouette.close();
    }

    private void bar(float x,float y,float a,float b){
        float length=(float)Math.hypot(a-x,b-y);
        float nx=(b-y)/length*1.6f,ny=(x-a)/length*1.6f;
        polygon(x+nx,y+ny,a+nx,b+ny,a-nx,b-ny,x-nx,y-ny);
        disk(x,y,1.6f);disk(a,b,1.6f);
    }

    private void rectangle(float x,float y,float a,float b){
        silhouette.addRect(x,y,a,b,Path.Direction.CW);
    }

    private void disk(float x,float y,float radius){
        silhouette.addCircle(x,y,radius,Path.Direction.CW);
    }

    private void buildShape(Ink.Glyph glyph){
        switch(glyph){
            case GRID->{for(int y:new int[]{3,14})for(int x:new int[]{3,14})rectangle(x,y,x+7,y+7);}
            case LIST->{
                rectangle(4,3,20,7);rectangle(4,7,7,9);rectangle(17,7,20,9);rectangle(4,9,20,12);
                rectangle(4,12,7,14);rectangle(14,12,20,14);rectangle(4,14,20,18);
                for(int x=4;x<=16;x+=4)polygon(x,18,x+4,18,x+2,21);
            }
            case WALLET->{rectangle(4,4,18,7);rectangle(3,8,14,20);rectangle(14,8,20,11);rectangle(14,17,20,20);rectangle(15,12,22,16);}
            case NETWORK->{for(int y=3;y<=17;y+=7){rectangle(3,y,17,y+4);rectangle(19,y,21,y+4);}}
            case GEAR->{for(int y=5;y<=19;y+=7){rectangle(3,y-.9f,21,y+.9f);disk(y==12?15:9,y,2.8f);}}
            case SEND->{bar(5,19,17,7);polygon(9,4,20,4,20,15);}
            case RECEIVE->{bar(7,17,19,5);polygon(4,9,4,20,15,20);}
            case SCAN->{for(int x:new int[]{3,21})for(int y:new int[]{3,21}){
                bar(x,y,x+(x==3?4:-4),y);bar(x,y,x,y+(y==3?4:-4));
            } rectangle(8,11,16,13);}
            case EYE->{
                silhouette.moveTo(2,12);
                silhouette.cubicTo(7,4,17,4,22,12);
                silhouette.cubicTo(17,20,7,20,2,12);
                silhouette.close();
                silhouette.setFillType(Path.FillType.EVEN_ODD);
                disk(12,12,3.1f);
            }
            case CLOSED_EYE->{
                silhouette.moveTo(2,10);
                silhouette.cubicTo(8,18,16,18,22,10);
                silhouette.lineTo(20,8);
                silhouette.cubicTo(15,14,9,14,4,8);
                silhouette.close();
            }
            case LOCK->{rectangle(5,10,19,21);bar(8,10,8,5);bar(8,5,16,5);bar(16,5,16,10);}
            case CHEVRON->polygon(5,9,19,9,12,16);
            case CHECK->{bar(4,12,10,18);bar(10,18,20,7);}
            case COPY->{rectangle(3,3,16,6);rectangle(3,6,6,16);rectangle(8,8,21,21);}
            case BACK->{rectangle(9,10,20,14);polygon(11,5,2,12,11,19);}
            case ARROW->{rectangle(4,10,15,14);polygon(13,5,22,12,13,19);}
        }
    }

    @Override protected void onDraw(Canvas canvas){
        int width=getWidth()-getPaddingLeft()-getPaddingRight();
        int height=getHeight()-getPaddingTop()-getPaddingBottom();
        float size=Math.min(width,height);
        if(size<=0)return;
        canvas.save();
        canvas.translate(getPaddingLeft()+(width-size)/2f,getPaddingTop()+(height-size)/2f);
        canvas.scale(size/24,size/24);
        canvas.drawPath(silhouette,paint);
        canvas.restore();
    }
}
