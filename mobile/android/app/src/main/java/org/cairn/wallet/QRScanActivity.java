package org.cairn.wallet;

import android.content.Intent;
import android.graphics.Color;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Size;
import android.view.Gravity;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.appcompat.app.AppCompatActivity;
import androidx.camera.core.Camera;
import androidx.camera.core.CameraSelector;
import androidx.camera.core.ImageAnalysis;
import androidx.camera.core.ImageProxy;
import androidx.camera.core.Preview;
import androidx.camera.core.resolutionselector.ResolutionSelector;
import androidx.camera.core.resolutionselector.ResolutionStrategy;
import androidx.camera.lifecycle.ProcessCameraProvider;
import androidx.camera.view.PreviewView;
import androidx.core.content.ContextCompat;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

public class QRScanActivity extends AppCompatActivity {
  private final ExecutorService decoder = Executors.newSingleThreadExecutor();
  private final AtomicBoolean finished = new AtomicBoolean();
  private ProcessCameraProvider provider;
  private ImageAnalysis analysis;
  private Camera camera;
  private long lastFrame;
  private boolean torch;
  private TextView hint;
  private final Handler timeout = new Handler(Looper.getMainLooper());

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    if (getSupportActionBar() != null) getSupportActionBar().hide();
    getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
    var root = new FrameLayout(this);
    root.setBackgroundColor(Color.rgb(17, 19, 28));
    var previewView = new PreviewView(this);
    previewView.setImplementationMode(PreviewView.ImplementationMode.COMPATIBLE);
    root.addView(previewView, new FrameLayout.LayoutParams(-1, -1));
    var header = new LinearLayout(this);
    header.setOrientation(LinearLayout.VERTICAL);
    header.setPadding(24, 48, 24, 24);
    header.setBackgroundColor(Color.argb(225, 17, 19, 28));
    var title = new TextView(this);
    title.setText(R.string.qr_title);
    title.setTextColor(Color.WHITE);
    title.setTextSize(23);
    header.addView(title);
    hint = new TextView(this);
    hint.setText(
        "pairing".equals(getIntent().getStringExtra("purpose"))
            ? R.string.qr_pair_hint
            : R.string.qr_address_hint);
    hint.setTextColor(Color.rgb(218, 208, 250));
    hint.setTextSize(16);
    hint.setPadding(0, 12, 0, 12);
    header.addView(hint);
    root.addView(header, new FrameLayout.LayoutParams(-1, -2, Gravity.TOP));
    var controls = new LinearLayout(this);
    controls.setPadding(20, 16, 20, 32);
    controls.setGravity(Gravity.CENTER);
    controls.setBackgroundColor(Color.argb(225, 17, 19, 28));
    var cancel = new Button(this);
    cancel.setText(R.string.qr_cancel);
    cancel.setOnClickListener(view -> finishResult(null, null));
    controls.addView(cancel, new LinearLayout.LayoutParams(0, -2, 1));
    var flash = new Button(this);
    flash.setText(R.string.qr_flash);
    flash.setEnabled(false);
    flash.setOnClickListener(view -> {
      if (camera != null) {
        torch = !torch;
        camera.getCameraControl().enableTorch(torch);
        flash.setText(torch ? R.string.qr_flash_off : R.string.qr_flash);
      }
    });
    controls.addView(flash, new LinearLayout.LayoutParams(0, -2, 1));
    root.addView(controls, new FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM));
    ViewCompat.setOnApplyWindowInsetsListener(
        root,
        (view, insets) -> {
          var bars = insets.getInsets(WindowInsetsCompat.Type.systemBars());
          header.setPadding(dp(24), bars.top + dp(20), dp(24), dp(20));
          controls.setPadding(dp(20), dp(12), dp(20), bars.bottom + dp(16));
          return insets;
        });
    setContentView(root);
    timeout.postDelayed(() -> finishResult(null, "Camera scan timed out. Try again."), 120000);
    var future = ProcessCameraProvider.getInstance(this);
    future.addListener(
        () -> {
          if (finished.get() || isFinishing() || isDestroyed()) return;
          try {
            provider = future.get();
            var preview = new Preview.Builder().build();
            preview.setSurfaceProvider(previewView.getSurfaceProvider());
            var resolution =
                new ResolutionSelector.Builder()
                    .setResolutionStrategy(
                        new ResolutionStrategy(
                            new Size(1280, 720),
                            ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER))
                    .build();
            analysis =
                new ImageAnalysis.Builder()
                    .setResolutionSelector(resolution)
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build();
            analysis.setAnalyzer(decoder, this::analyze);
            CameraSelector selector =
                provider.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)
                    ? CameraSelector.DEFAULT_BACK_CAMERA
                    : CameraSelector.DEFAULT_FRONT_CAMERA;
            camera = provider.bindToLifecycle(this, selector, preview, analysis);
            flash.setEnabled(camera.getCameraInfo().hasFlashUnit());
          } catch (SecurityException denied) {
            finishResult(null, "Camera permission denied");
          } catch (Exception unavailable) {
            finishResult(null, "Camera unavailable. Enter the details manually.");
          }
        },
        ContextCompat.getMainExecutor(this));
  }

  private int dp(int value) {
    return Math.round(value * getResources().getDisplayMetrics().density);
  }

  private void analyze(ImageProxy frame) {
    try {
      long now = SystemClock.elapsedRealtime();
      if (finished.get() || now - lastFrame < 200)
        return; // At most five analyses/second, one latest frame queued.
      lastFrame = now;
      var plane = frame.getPlanes()[0];
      String value =
          QRDecoder.decode(
              plane.getBuffer(),
              frame.getWidth(),
              frame.getHeight(),
              plane.getRowStride(),
              plane.getPixelStride());
      if (value != null) runOnUiThread(() -> finishResult(value, null));
    } catch (IllegalArgumentException invalid) {
      runOnUiThread(() -> {
        if (!finished.get()) hint.setText(R.string.qr_clear_hint);
      });
    } finally {
      frame.close();
    }
  }

  private void finishResult(String value, String error) {
    if (!finished.compareAndSet(false, true)) return;
    Intent result = new Intent();
    if (value != null) result.putExtra("value", value);
    if (error != null) result.putExtra("error", error);
    setResult(value != null ? RESULT_OK : RESULT_CANCELED, result);
    finish();
  }

  @Override
  protected void onDestroy() {
    finished.set(true);
    timeout.removeCallbacksAndMessages(null);
    if (analysis != null) analysis.clearAnalyzer();
    if (provider != null) provider.unbindAll();
    decoder.shutdownNow();
    super.onDestroy();
  }
}
