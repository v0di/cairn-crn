package org.cairn.wallet;

import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.TextView;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {
  private TextView cover;

  @Override
  public void onCreate(Bundle state) {
    registerPlugin(CairnWalletPlugin.class);
    super.onCreate(state);
    if (!BuildConfig.DEBUG) getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
  }

  @Override
  public void onPause() {
    if (bridge != null)
      bridge
          .getWebView()
          .evaluateJavascript("window.dispatchEvent(new Event('cairn-native-lock'));", null);
    cover = new TextView(this);
    cover.setText("Cairn Wallet\nYour wallet is locked");
    cover.setGravity(Gravity.CENTER);
    cover.setTextSize(20);
    cover.setTextColor(Color.rgb(119, 85, 223));
    cover.setBackgroundColor(Color.rgb(247, 248, 251));
    ((ViewGroup) getWindow().getDecorView())
        .addView(
            cover,
            new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    super.onPause();
  }

  @Override
  public void onResume() {
    super.onResume();
    if (cover != null) {
      ((ViewGroup) cover.getParent()).removeView(cover);
      cover = null;
    }
  }
}
