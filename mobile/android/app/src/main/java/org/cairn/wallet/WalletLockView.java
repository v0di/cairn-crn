package org.cairn.wallet;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.View;
import android.view.animation.LinearInterpolator;

final class WalletLockView extends View {
  private static final long MOTION_MS = 520;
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

  @Override protected void onDraw(Canvas canvas) {
    super.onDraw(canvas);
    float scale = Math.min(getWidth() / 70f, getHeight() / 32f);
    canvas.save();
    canvas.translate((getWidth() - 70 * scale) / 2, (getHeight() - 32 * scale) / 2);
    canvas.scale(scale, scale);
    float turn = Math.max(0, Math.min(1, (phase - 0.25f) / 0.5f));
    turn = turn * turn * (3 - 2 * turn);
    float opening = locked ? 1 - turn : turn;
    float lift = 5 * opening;
    shackle.rewind();
    shackle.moveTo(22, 14);
    shackle.cubicTo(22, 2 - lift, 8, 2 - lift, 8 - 2 * opening, 14 - lift);
    canvas.drawPath(shackle, ink);
    canvas.drawRoundRect(5, 14, 26, 28, 2, 2, ink);
    canvas.drawCircle(15.5f, 20.5f, 1, ink);
    canvas.drawLine(15.5f, 21.5f, 15.5f, 24.5f, ink);
    if (phase > 0 && phase < 1) {
      float travel = (float) Math.sin(Math.PI * phase);
      canvas.translate(61 - 45.5f * travel, 21);
      canvas.rotate((turn - 0.5f) * (locked ? -63 : 63) * travel);
      int alpha = ink.getAlpha();
      ink.setAlpha(Math.round(alpha * Math.min(1, travel / 0.8f)));
      canvas.drawCircle(12, 0, 3, ink);
      canvas.drawLine(0, 0, 9, 0, ink);
      canvas.drawLine(0, 0, 0, 3, ink);
      canvas.drawLine(4, 0, 4, 2.5f, ink);
      ink.setAlpha(alpha);
    }
    canvas.restore();
  }
}
