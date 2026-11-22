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
                 int positiveBg, int warningBg, int errorBg) {}

  record Portfolio(int surface, int border, int text, int muted, int amount) {}

  private static final Portfolio PORTFOLIO_LIGHT =
      new Portfolio(0xFFE1F0FC, 0xFFAACCE8, 0xFF0C2942, 0xFF345D83, 0xFF126853);
  private static final Portfolio PORTFOLIO_DARK =
      new Portfolio(0xFF103461, 0xFF476F97, 0xFFF4FAFF, 0xFFBFDDFC, 0xFF9AF2D5);

  static Portfolio portfolio(boolean dark) { return dark ? PORTFOLIO_DARK : PORTFOLIO_LIGHT; }

  private static final Palette LIGHT = new Palette(
      0xFFEAF2FA, 0xFFFBFDFF, 0xFFF3F8FE, 0xFFC7D9EB, 0xFF0C2942, 0xFF455E77,
      0xFF154989, 0xFF194AA7, 0xFFDFEDFD, 0xFF126853, 0xFF805014, 0xFFA12D4B,
      0xFFE4F5ED, 0xFFFFF2DA, 0xFFFFEDF2);
  private static final Palette DARK = new Palette(
      0xFF0B1625, 0xFF122339, 0xFF0D1B2D, 0xFF314964, 0xFFF1F7FF, 0xFFB4C9E1,
      0xFF86C6FF, 0xFF245BBB, 0xFF1B3656, 0xFF75E0BC, 0xFFFFD48C, 0xFFFFAABD,
      0xFF1A3836, 0xFF3E3024, 0xFF422A3B);

  enum Mark { OVERVIEW, SEND, RECEIVE, ACTIVITY, SETTINGS, EYE, HIDDEN, SUN, MOON, REWARD, NODE }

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
        surface(fill, border, radius, stroke), surface(0xFFFBFDFF, 0, radius, 0));
  }

  static final class Illustration extends View {
    private final Paint brush = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Mark mark;
    private final int color;

    public Illustration(Context context) {
      this(context, Mark.OVERVIEW, LIGHT.purple());
    }

    Illustration(Context context, Mark mark, int color) {
      super(context);
      this.mark = mark;
      this.color = color;
      setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    @Override protected void onDraw(Canvas canvas) {
      super.onDraw(canvas);
      canvas.save();
      canvas.translate(getWidth() / 2f, getHeight() / 2f);
      float scale = Math.min(getWidth(), getHeight()) / 24f;
      canvas.scale(scale, scale);
      canvas.translate(-12, -12);
      drawSymbol(canvas);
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
          android.graphics.Path moon = new android.graphics.Path();
          moon.moveTo(11, 3.2f);
          moon.cubicTo(5.3f, 3.9f, 2.7f, 8.2f, 3.2f, 13.5f);
          moon.cubicTo(3.8f, 20.3f, 13.4f, 24.2f, 18.9f, 17.9f);
          moon.cubicTo(20.3f, 16.3f, 20.8f, 14.7f, 21, 12.9f);
          moon.cubicTo(14.6f, 16.5f, 7.3f, 10.2f, 11, 3.2f);
          moon.close();
          canvas.drawPath(moon, brush);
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
      }
    }
  }
}
