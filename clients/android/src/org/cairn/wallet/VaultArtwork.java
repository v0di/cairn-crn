package org.cairn.wallet;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.View;

final class VaultArtwork extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path shackle = new Path();
    private final Surface.Palette skin;
    private final boolean opening;
    private final boolean run;
    private ValueAnimator animation;
    private float phase;

    public VaultArtwork(Context context) {
        this(context, new Surface(context, false).p, false, false);
    }

    VaultArtwork(Context context, Surface.Palette palette, boolean opening, boolean run) {
        super(context);
        skin = palette;
        this.opening = opening;
        this.run = run;
        shackle.moveTo(128, 70);
        shackle.lineTo(128, 48);
        shackle.cubicTo(128, 14, 76, 14, 76, 48);
        shackle.lineTo(76, 67);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    @Override protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        if (!run || !ValueAnimator.areAnimatorsEnabled()) {
            phase = 1;
            return;
        }
        animation = ValueAnimator.ofFloat(0, 1);
        animation.setDuration(760);
        animation.setInterpolator(new android.view.animation.LinearInterpolator());
        animation.addUpdateListener(tick -> { phase = (float) tick.getAnimatedValue(); invalidate(); });
        animation.start();
    }

    @Override protected void onDetachedFromWindow() {
        if (animation != null) animation.cancel();
        super.onDetachedFromWindow();
    }

    private static float ease(float value) {
        float x = Math.max(0, Math.min(1, value));
        return x * x * (3 - 2 * x);
    }

    @Override protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        float scale = Math.min(getWidth() / 236f, getHeight() / 132f);
        canvas.save();
        canvas.translate((getWidth() - 236f * scale) / 2, (getHeight() - 132f * scale) / 2);
        canvas.scale(scale, scale);
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(skin.vault());
        canvas.drawRoundRect(0, 0, 236, 132, 15, 15, paint);
        float raised = opening ? ease((phase - 0.63f) / 0.34f) : 1 - ease(phase / 0.42f);
        paint.setColor(skin.accent());
        paint.setStrokeWidth(8);
        paint.setStrokeCap(Paint.Cap.ROUND);
        paint.setStyle(Paint.Style.STROKE);
        canvas.save();
        canvas.rotate(raised * 16, 128, 69);
        canvas.drawPath(shackle, paint);
        canvas.restore();
        paint.setStyle(Paint.Style.FILL);
        canvas.drawRoundRect(60, 64, 144, 111, 9, 9, paint);
        paint.setColor(skin.primaryText());
        canvas.drawCircle(102, 84, 5, paint);
        canvas.drawRoundRect(100, 83, 104, 96, 2, 2, paint);
        float insertion = opening ? ease((phase - 0.04f) / 0.37f) : 1 - ease((phase - 0.64f) / 0.35f);
        if (insertion > 0 && phase < 0.995f) {
            float turn = ease((phase - 0.42f) / 0.27f);
            canvas.translate(154 - 52 * insertion, 85);
            canvas.rotate(-32 * (opening ? turn : 1 - turn));
            paint.setColor(skin.paper() == 0xff141917 ? 0xffffdcaa : 0xff8d5928);
            paint.setStrokeWidth(5);
            paint.setStyle(Paint.Style.STROKE);
            canvas.drawCircle(46, 0, 11, paint);
            canvas.drawLine(0, 0, 35, 0, paint);
            canvas.drawLine(5, 0, 5, 7, paint);
            canvas.drawLine(16, 0, 16, 5, paint);
        }
        canvas.restore();
    }
}
