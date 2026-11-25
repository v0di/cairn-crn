package org.cairn.wallet;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Rect;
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
    // Phosphor Web 2.1.2 Fill code points. Desktop uses the same font and map.
    enum Glyph {
        GRID('\ue464'), LIST('\ue3ec'), WALLET('\ue68a'), NETWORK('\uedde'),
        GEAR('\ue434'), SEND('\ue522'), RECEIVE('\ue51c'), REWARD('\ue1da'), SCAN('\uebb6'),
        EYE('\ue220'), CLOSED_EYE('\ue224'), LOCK('\ue308'), LOCK_OPEN('\ue30a'),
        COPY('\ue1ca'), BACK('\ue3d0'), FORWARD('\ue3d0');

        final String character;

        Glyph(char character) {
            this.character = Character.toString(character);
        }

        boolean isNavigation() {
            return this == BACK || this == FORWARD;
        }
    }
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
    private final Typeface regular, semibold, icons;
    private final Bitmap mountain;

    Ink(Context context, boolean dark) {
        this.context=context; this.dark=dark; p=palette(dark);
        regular=Typeface.createFromAsset(context.getAssets(),"Inter-Regular.ttf");
        semibold=Typeface.createFromAsset(context.getAssets(),"Inter-SemiBold.ttf");
        icons=Typeface.createFromAsset(context.getAssets(),"Phosphor-Fill.ttf");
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
    View icon(Glyph glyph,int color){
        var icon=new SolidIcon(context,icons,glyph,color);
        if(glyph==Glyph.BACK)icon.setRotation(180);
        return icon;
    }
    View iconButton(Glyph glyph,String title,Runnable handler){
        var frame=new FrameLayout(context);
        frame.setMinimumWidth(dp(44));frame.setMinimumHeight(dp(44));
        var size=new FrameLayout.LayoutParams(dp(22),dp(22),Gravity.CENTER);
        frame.addView(icon(glyph,p.text),size);
        boolean borderless=glyph.isNavigation()||glyph==Glyph.EYE||glyph==Glyph.CLOSED_EYE;
        clickable(frame,title,borderless?Color.TRANSPARENT:p.paper,borderless?0:p.line,handler);
        return frame;
    }
    LinearLayout button(String title,Glyph glyph,boolean primary,Runnable action){
        var control=row();control.setGravity(Gravity.CENTER);control.setMinimumHeight(dp(46));
        control.setPadding(dp(8),dp(9),dp(8),dp(9));
        int foreground=primary?p.actionText:p.text;
        var titleView=centered(title,13,foreground,true);
        control.addView(titleView,new LinearLayout.LayoutParams(-2,-2));
        if(glyph!=null){
            var geometry=new LinearLayout.LayoutParams(dp(19),dp(19));
            if(glyph==Glyph.FORWARD){
                geometry.setMarginStart(dp(6));
                control.addView(icon(glyph,foreground),geometry);
            }else{
                geometry.setMarginEnd(dp(6));
                control.addView(icon(glyph,foreground),0,geometry);
            }
        }
        boolean navigation=glyph!=null&&glyph.isNavigation();
        clickable(control,title,primary?p.action:p.paper,primary||navigation?0:p.line,action);
        return control;
    }
    void clickable(View view,String title,int color,int border,Runnable handler){
        view.setContentDescription(title);view.setFocusable(true);view.setClickable(true);
        view.setBackground(new RippleDrawable(ColorStateList.valueOf(dark?0x44b9e4d4:0x332e6c60),surface(color,0,border),surface(Color.WHITE,0,0)));
        view.setOnClickListener(ignored->handler.run());
    }
}

final class SolidIcon extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    private final Rect ink = new Rect();
    private final String character;
    private float x;
    private float baseline;
    private boolean drawable;

    public SolidIcon(Context owner) {
        this(owner, Typeface.createFromAsset(owner.getAssets(), "Phosphor-Fill.ttf"),
            Ink.Glyph.GRID, Color.BLACK);
    }

    SolidIcon(Context owner, Typeface face, Ink.Glyph glyph, int color) {
        super(owner);
        character = glyph.character;
        paint.setTypeface(face);
        paint.setColor(color);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    @Override protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        int availableWidth = width - getPaddingLeft() - getPaddingRight();
        int availableHeight = height - getPaddingTop() - getPaddingBottom();
        int extent = Math.min(availableWidth, availableHeight);
        drawable = extent > 0;
        if (!drawable) return;
        paint.setTextSize(extent);
        paint.getTextBounds(character, 0, character.length(), ink);
        x = getPaddingLeft() + availableWidth / 2f - ink.exactCenterX();
        baseline = getPaddingTop() + availableHeight / 2f - ink.exactCenterY();
    }

    @Override protected void onDraw(Canvas canvas) {
        if (drawable) canvas.drawText(character, x, baseline, paint);
    }
}
