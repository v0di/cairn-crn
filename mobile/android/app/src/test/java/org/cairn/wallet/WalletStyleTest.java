package org.cairn.wallet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class WalletStyleTest {
  @Test public void sharedDesktopPaletteKeepsTextAndMessagesReadable() {
    for (boolean dark : new boolean[]{false, true}) {
      var style = WalletStyle.palette(dark);
      assertContrast(style.text(), style.canvas());
      assertContrast(style.muted(), style.surface());
      assertContrast(style.purple(), style.soft());
      assertContrast(0xFFFFFFFF, style.primary());
      assertContrast(style.green(), style.positiveBg());
      assertContrast(style.amber(), style.warningBg());
      assertContrast(style.red(), style.errorBg());
    }
  }

  @Test public void portfolioFollowsAppearanceAndKeepsAllTextReadable() {
    var light = WalletStyle.portfolio(false);
    var dark = WalletStyle.portfolio(true);
    assertNotEquals(light.surface(), dark.surface());
    assertNotEquals(light.text(), dark.text());
    for (var colors : new WalletStyle.Portfolio[]{light, dark}) {
      assertContrast(colors.text(), colors.surface());
      assertContrast(colors.muted(), colors.surface());
      assertContrast(colors.amount(), colors.surface());
    }
  }

  @Test public void amountsKeepEveryGrainAndRejectUnexpectedInput() {
    assertEquals("20999999.9769", WalletStyle.amount("2099999997690000"));
    assertEquals("-0.00000001", WalletStyle.amount("-1"));
    assertEquals("0", WalletStyle.amount("0"));
    assertEquals("—", WalletStyle.amount("1e999999"));
    assertEquals("—", WalletStyle.amount(null));
  }

  private static void assertContrast(int foreground, int background) {
    double a = luminance(foreground);
    double b = luminance(background);
    assertTrue((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) >= 4.5);
  }

  private static double luminance(int rgb) {
    return 0.2126 * linear((rgb >>> 16) & 255)
        + 0.7152 * linear((rgb >>> 8) & 255)
        + 0.0722 * linear(rgb & 255);
  }

  private static double linear(int component) {
    double raw = component / 255.0;
    return raw <= 0.04045 ? raw / 12.92 : Math.pow((raw + 0.055) / 1.055, 2.4);
  }
}
