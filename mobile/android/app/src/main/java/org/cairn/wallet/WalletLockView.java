package org.cairn.wallet;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.View;
import android.view.animation.LinearInterpolator;

final class WalletLockView extends View {
  private static final long MOTION_MS = 560;
  private final Paint ink = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final Path shackle = new Path();
  private final boolean locked;
  private final long elapsed;
  private ValueAnimator animator;
  private float phase;

  public WalletLockView(Context context) {
    this(context, true, WalletStyle.palette(false).amber(), MOTION_MS);
  }

  WalletLockView(Context context, boolean locked, int color, long elapsed) {
    super(context);
    this.locked = locked;
    this.elapsed = elapsed;
    shackle.moveTo(41, 24);
    shackle.lineTo(41, 14);
    shackle.cubicTo(41, 2, 21, 2, 21, 14);
    shackle.lineTo(21, 24);
    ink.setColor(color);
    ink.setStrokeWidth(1.8f);
    ink.setStyle(Paint.Style.STROKE);
    ink.setStrokeJoin(Paint.Join.ROUND);
    ink.setStrokeCap(Paint.Cap.ROUND);
    setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
  }

  @Override protected void onAttachedToWindow() {
    super.onAttachedToWindow();
    if (!ValueAnimator.areAnimatorsEnabled() || elapsed >= MOTION_MS) {
      phase = 1;
      return;
    }
    animator = ValueAnimator.ofFloat(0, 1);
    animator.setInterpolator(new LinearInterpolator());
    animator.setDuration(MOTION_MS);
    animator.addUpdateListener(value -> {
      phase = (float) value.getAnimatedValue();
      invalidate();
    });
    animator.start();
    animator.setCurrentPlayTime(Math.max(0, elapsed));
  }

  @Override protected void onDetachedFromWindow() {
    if (animator != null) animator.cancel();
    super.onDetachedFromWindow();
  }

  private static float ease(float value) {
    float x = Math.max(0, Math.min(1, value));
    return x * x * (3 - 2 * x);
  }

  @Override protected void onDraw(Canvas canvas) {
    super.onDraw(canvas);
    float scale = Math.min(getWidth() / 83f, getHeight() / 44f);
    canvas.save();
    canvas.translate((getWidth() - 83 * scale) / 2, (getHeight() - 44 * scale) / 2);
    canvas.scale(scale, scale);
    float turned = ease((phase - 0.28f) / 0.4f);
    float opening = locked ? 1 - turned : turned;
    canvas.save();
    canvas.rotate(23 * opening, 41, 24);
    canvas.drawPath(shackle, ink);
    canvas.restore();

    int alpha = ink.getAlpha();
    ink.setStyle(Paint.Style.FILL);
    ink.setAlpha(38);
    canvas.drawRoundRect(16, 22, 46, 41, 3, 3, ink);
    ink.setStyle(Paint.Style.STROKE);
    ink.setAlpha(alpha);
    canvas.drawRoundRect(16, 22, 46, 41, 3, 3, ink);
    canvas.drawCircle(31, 30, 1.8f, ink);
    canvas.drawLine(31, 32, 31, 35, ink);

    float insertion = ease(phase / 0.32f) * (1 - ease((phase - 0.7f) / 0.3f));
    if (insertion > 0) {
      canvas.translate(59 - 28 * insertion, 30);
      float twist = (float) Math.sin(Math.PI * turned);
      canvas.rotate(twist * (locked ? 25 : -25));
      ink.setAlpha(Math.round(alpha * Math.min(1, insertion * 2)));
      canvas.drawCircle(19, 0, 4, ink);
      canvas.drawLine(0, 0, 15, 0, ink);
      canvas.drawLine(2, 0, 2, 4, ink);
      canvas.drawLine(7, 0, 7, 3, ink);
      ink.setAlpha(alpha);
    }
    canvas.restore();
  }
}
