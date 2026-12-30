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
    static final int CONTROL_RADIUS=7, CARD_RADIUS=11, PAGE_INSET=16, SECTION_GAP=12, INLINE_GAP=6;
    enum Glyph {
        GRID('\ue464'), LIST('\ue3ec'), WALLET('\ue68a'), NETWORK('\uedde'),
        LIGHTNING('\ue2de'), LIGHTNING_OFF('\ue2e0'),
        DOWNLOAD('\ue20a'), UPLOAD('\ue4be'),
        GEAR('\ue434'), SEND('\ue522'), RECEIVE('\ue51c'), REWARD('\ue1da'), SCAN('\uebb6'),
        EYE('\ue220'), CLOSED_EYE('\ue224'), LOCK('\ue308'), LOCK_OPEN('\ue30a'),
        MORE('\ue20a'), COPY('\ue1ca'), PENCIL('\ue3b4'), BACKUP('\ue010'), TRASH('\ue4a6');

        final String character;

        Glyph(char character) {
            this.character = Character.toString(character);
        }


    }
    record Palette(int canvas,int paper,int layer,int text,int quiet,int line,int teal,int action,int actionText,int selected,int green,int amber,int red,
                   int balanceFill,int balanceInk,int balanceQuiet,int balanceRule) {}

    static Palette palette(boolean dark) {
        return dark
            ? new Palette(0xff131e27,0xff1b2a34,0xff263944,0xfff4f6f5,0xffb4c3c6,0xff374c58,0xffa4dbec,0xffa4dbec,0xff152b37,0xff294856,0xff8cdbac,0xfff0d28a,0xffffb7b6,
                0xff243d4b,0xfff4f6f5,0xffb4c3c6,0xff374c58)
            : new Palette(0xfff5f4ef,0xfffffefa,0xffeaece7,0xff192e38,0xff53636b,0xffd9ded9,0xff215b72,0xff174f66,0xffffffff,0xffdfeaec,0xff1b693e,0xff7b560a,0xff9d353b,
                0xffdcebee,0xff192e38,0xff53636b,0xffd9ded9);
    }

    final Context context;
    final Palette p;
    final boolean dark;
    final Typeface regular;
    private final Typeface semibold, icons;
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
        states.addState(new int[]{android.R.attr.state_focused,android.R.attr.state_hovered},surface(hoverFill(fill),CONTROL_RADIUS,p.teal));
        states.addState(new int[]{android.R.attr.state_focused},surface(fill,CONTROL_RADIUS,p.teal));
        states.addState(new int[]{android.R.attr.state_hovered},surface(hoverFill(fill),CONTROL_RADIUS,p.line));
        states.addState(new int[]{},surface(fill,CONTROL_RADIUS,p.line));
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
    TextView sectionTitle(String text,int size){
        var title=label(text,size,p.text,true);
        title.setAccessibilityHeading(true);
        return title;
    }
    LinearLayout card(int inset){
        var panel=column();panel.setPadding(dp(inset),dp(inset),dp(inset),dp(inset));
        panel.setBackground(surface(p.paper,CARD_RADIUS,p.line));return panel;
    }
    void add(LinearLayout parent,View child,int topDp){
        var position=new LinearLayout.LayoutParams(-1,-2);position.topMargin=dp(topDp);parent.addView(child,position);
    }
    void expand(LinearLayout row,View child){
        row.addView(child,new LinearLayout.LayoutParams(0,-2,1));
    }
    void adjacent(LinearLayout row,View control,boolean weighted){
        var position=new LinearLayout.LayoutParams(weighted?0:-2,-2,weighted?1f:0f);
        if(row.getChildCount()!=0)position.setMarginStart(dp(INLINE_GAP));
        row.addView(control,position);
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
        return icon;
    }
    View inlineCopy(String title,Runnable handler){
        var slot=new FrameLayout(context);
        var glyph=new SolidIcon(context,icons,Glyph.COPY,p.quiet);
        glyph.followParentTint(new ColorStateList(
            new int[][]{{android.R.attr.state_pressed},{android.R.attr.state_hovered},{android.R.attr.state_focused},{}},
            new int[]{p.teal,p.teal,p.teal,p.quiet}));
        slot.addView(glyph,new FrameLayout.LayoutParams(dp(14),dp(14),Gravity.CENTER));
        slot.setLayoutParams(new LinearLayout.LayoutParams(dp(48),dp(48)));
        slot.setContentDescription(title);
        slot.setTooltipText(title);
        slot.setFocusable(true);
        slot.setDefaultFocusHighlightEnabled(false);
        slot.setOnClickListener(ignored->handler.run());
        return slot;
    }

    View iconButton(Glyph glyph,String title,Runnable handler){
        return iconButton(glyph,title,p.text,handler);
    }
    View iconButton(Glyph glyph,String title,int color,Runnable handler){
        var frame=new FrameLayout(context);
        frame.setMinimumWidth(dp(44));frame.setMinimumHeight(dp(44));
        var size=new FrameLayout.LayoutParams(dp(22),dp(22),Gravity.CENTER);
        frame.addView(icon(glyph,color),size);
        clickable(frame,title,Color.TRANSPARENT,0,handler);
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
            geometry.setMarginEnd(dp(INLINE_GAP));
            control.addView(icon(glyph,foreground),0,geometry);
        }
        clickable(control,title,primary?p.action:p.layer,0,action);
        return control;
    }
    private int hoverFill(int color){
        if(color==Color.TRANSPARENT)return p.layer;
        int target=color==p.action?p.text:p.teal;
        return Color.rgb(
            Math.round(Color.red(color)*.79f+Color.red(target)*.21f),
            Math.round(Color.green(color)*.79f+Color.green(target)*.21f),
            Math.round(Color.blue(color)*.79f+Color.blue(target)*.21f));
    }
    void clickable(View view,String title,int color,int border,Runnable handler){
        view.setContentDescription(title);view.setFocusable(true);view.setClickable(true);
        var fill=new StateListDrawable();
        fill.addState(new int[]{android.R.attr.state_hovered},surface(hoverFill(color),CONTROL_RADIUS,border));
        fill.addState(new int[]{},surface(color,CONTROL_RADIUS,border));
        view.setBackground(new RippleDrawable(ColorStateList.valueOf(dark?0x44a4dbec:0x33215b72),fill,surface(Color.WHITE,CONTROL_RADIUS,0)));
        view.setOnClickListener(ignored->handler.run());
    }
}

final class SolidIcon extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    private final Rect ink = new Rect();
    private final String character;
    private ColorStateList stateColors;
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

    void followParentTint(ColorStateList colors) {
        stateColors = colors;
        setDuplicateParentStateEnabled(true);
        refreshDrawableState();
    }

    @Override protected void drawableStateChanged() {
        super.drawableStateChanged();
        if (stateColors == null) return;
        int color = stateColors.getColorForState(getDrawableState(), stateColors.getDefaultColor());
        if (paint.getColor() != color) {
            paint.setColor(color);
            invalidate();
        }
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
