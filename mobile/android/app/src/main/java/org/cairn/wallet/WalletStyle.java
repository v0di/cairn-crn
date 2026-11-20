package org.cairn.wallet;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.view.View;

final class WalletStyle {
  record Palette(int canvas, int surface, int inset, int line, int text, int muted,
                 int purple, int primary, int soft, int green, int amber, int red,
                 int stone, int orbit, int positiveBg, int warningBg, int errorBg) {}

  private static final Palette LIGHT = new Palette(
      0xFFF7F8FB, 0xFFFFFFFF, 0xFFF8F6FB, 0xFFE7E3EF, 0xFF242436, 0xFF686578,
      0xFF5E3EB4, 0xFF6B49CE, 0xFFF0EBFB, 0xFF226B58, 0xFF865517, 0xFF9B3746,
      0xFFF0E9FA, 0xFFE5D9F5, 0xFFEBF6F0, 0xFFFFF4DE, 0xFFFBECEF);
  private static final Palette DARK = new Palette(
      0xFF15141E, 0xFF201E2B, 0xFF191723, 0xFF3A3549, 0xFFF3EFF8, 0xFFB6AEC6,
      0xFFC1AAFF, 0xFF7353D3, 0xFF352A4E, 0xFF90D5B6, 0xFFEAD098, 0xFFFFB4B4,
      0xFF49395F, 0xFF5A4774, 0xFF253831, 0xFF3D3127, 0xFF462D36);

  enum Mark { BRAND, STONES, OVERVIEW, SEND, RECEIVE, ACTIVITY, SETTINGS, EYE, HIDDEN, SUN, MOON, REWARD, NODE }

  private WalletStyle() {}

  static Palette palette(boolean dark) { return dark ? DARK : LIGHT; }

  static String amount(String grains) {
    if (grains == null || !grains.matches("-?[0-9]{1,16}")) return "—";
    try {
      return new java.math.BigDecimal(grains).movePointLeft(8).stripTrailingZeros().toPlainString();
    } catch (NumberFormatException error) {
      return "—";
    }
  }

  static GradientDrawable surface(int fill, int border, int radius, int stroke) {
    GradientDrawable drawable = new GradientDrawable();
    drawable.setColor(fill);
    drawable.setCornerRadius(radius);
    if (stroke > 0) drawable.setStroke(stroke, border);
    return drawable;
  }

  static RippleDrawable control(int fill, int border, int ink, int radius, int stroke) {
    return new RippleDrawable(ColorStateList.valueOf((ink & 0x00FFFFFF) | 0x24000000),
        surface(fill, border, radius, stroke), surface(0xFFFFFFFF, 0, radius, 0));
  }

  static final class Illustration extends View {
    private static final float[][] ROCKS = {{-2, 40, 47, 13, -7}, {5, 17, 37, 12, 8},
        {0, -6, 26, 11, -10}, {2, -26, 17, 10, 10}};
    private final Paint brush = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Mark mark;
    private final int color;
    private final int outline;

    public Illustration(Context context) {
      this(context, Mark.BRAND, LIGHT.purple(), 0);
    }

    Illustration(Context context, Mark mark, int color, int outline) {
      super(context);
      this.mark = mark;
      this.color = color;
      this.outline = outline;
      setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    @Override protected void onDraw(Canvas canvas) {
      super.onDraw(canvas);
      canvas.save();
      canvas.translate(getWidth() / 2f, getHeight() / 2f);
      if (mark == Mark.BRAND || mark == Mark.STONES) {
        float scale = Math.min(getWidth(), getHeight()) / (mark == Mark.STONES ? 156f : 108f);
        canvas.scale(scale, scale);
        if (mark == Mark.STONES) {
          ellipse(canvas, 0, 4, 67, 49, -31, outline, false);
          ellipse(canvas, 4, 4, 73, 42, 25, outline, false);
        }
        canvas.translate(0, -7);
        for (float[] stone : ROCKS) {
          ellipse(canvas, stone[0], stone[1], stone[2], stone[3], stone[4], color, true);
          if (mark == Mark.STONES) {
            ellipse(canvas, stone[0], stone[1], stone[2], stone[3], stone[4], outline, false);
          }
        }
      } else {
        float scale = Math.min(getWidth(), getHeight()) / 24f;
        canvas.scale(scale, scale);
        canvas.translate(-12, -12);
        drawSymbol(canvas);
      }
      canvas.restore();
    }

    private void ellipse(Canvas canvas, float x, float y, float w, float h, float rotation,
                         int ink, boolean fill) {
      canvas.save();
      canvas.translate(x, y);
      canvas.rotate(rotation);
      brush.setColor(ink);
      brush.setStrokeWidth(1.1f);
      brush.setStyle(fill ? Paint.Style.FILL : Paint.Style.STROKE);
      canvas.drawOval(-w, -h, w, h, brush);
      canvas.restore();
    }

    private void drawSymbol(Canvas canvas) {
      brush.setColor(color);
      brush.setStrokeWidth(1.7f);
      brush.setStyle(Paint.Style.STROKE);
      brush.setStrokeCap(Paint.Cap.ROUND);
      brush.setStrokeJoin(Paint.Join.ROUND);
      switch (mark) {
        case OVERVIEW -> {
          canvas.drawRoundRect(3, 5, 21, 19, 3, 3, brush);
          canvas.drawLine(4, 9, 20, 9, brush);
          canvas.drawLine(7, 14, 11, 14, brush);
        }
        case SEND, RECEIVE -> {
          boolean send = mark == Mark.SEND;
          float arrow = send ? 5 : 16;
          float base = send ? 10 : 11;
          canvas.drawLine(12, 5, 12, 16, brush);
          canvas.drawLine(7, base, 12, arrow, brush);
          canvas.drawLine(17, base, 12, arrow, brush);
          canvas.drawLine(5, 20, 19, 20, brush);
        }
        case ACTIVITY -> {
          canvas.drawLine(5, 6, 19, 6, brush);
          canvas.drawLine(5, 12, 15, 12, brush);
          canvas.drawLine(5, 18, 19, 18, brush);
        }
        case SETTINGS -> {
          canvas.drawLine(4, 7, 20, 7, brush);
          canvas.drawLine(4, 17, 20, 17, brush);
          brush.setStrokeWidth(3);
          canvas.drawLine(9, 5, 9, 9, brush);
          canvas.drawLine(15, 15, 15, 19, brush);
        }
        case EYE, HIDDEN -> {
          canvas.drawOval(3, 7, 21, 17, brush);
          canvas.drawCircle(12, 12, 2.5f, brush);
          if (mark == Mark.HIDDEN) canvas.drawLine(4, 4, 20, 20, brush);
        }
        case SUN -> {
          canvas.drawCircle(12, 12, 4, brush);
          for (int i = 0; i < 8; i++) {
            canvas.drawLine(12, 3, 12, 5, brush);
            canvas.rotate(45, 12, 12);
          }
        }
        case MOON -> {
          canvas.drawArc(4, 4, 20, 20, 25, 253, false, brush);
          canvas.drawArc(10, 3.5f, 22, 15.5f, 53, 143, false, brush);
        }
        case REWARD -> {
          canvas.drawRoundRect(5, 6, 19, 18, 4, 4, brush);
          canvas.drawLine(9, 12, 15, 12, brush);
          canvas.drawLine(12, 9, 12, 15, brush);
        }
        case NODE -> {
          canvas.drawRoundRect(4, 5, 20, 11, 2, 2, brush);
          canvas.drawRoundRect(4, 13, 20, 19, 2, 2, brush);
          canvas.drawPoint(16, 8, brush);
          canvas.drawPoint(16, 16, brush);
        }
        default -> { }
      }
    }
  }
}
