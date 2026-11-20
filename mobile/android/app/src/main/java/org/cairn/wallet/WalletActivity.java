package org.cairn.wallet;

import android.Manifest;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;
import androidx.appcompat.app.AppCompatDelegate;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import com.google.zxing.BarcodeFormat;
import com.google.zxing.qrcode.QRCodeWriter;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;

public final class WalletActivity extends AppCompatActivity {
  private static final String[] NETWORKS = {"regtest", "testnet", "mainnet"};
  private static final byte[] EMPTY = new byte[0];
  private static final long REFRESH_MS = 4_000;
  private static final long RETRY_MS = 12_000;
  private enum Tone { GOOD, WARNING, ERROR }
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private final Handler main = new Handler(Looper.getMainLooper());
  private final Runnable refresh = this::refreshVisibleWallet;
  private RustBridge core;
  private String network = "regtest";
  private String page = "Wallet";
  private JSONObject wallet = new JSONObject();
  private JSONObject balance = new JSONObject();
  private JSONObject history = new JSONObject();
  private boolean busy;
  private boolean closed;
  private boolean foreground;
  private boolean refreshing;
  private boolean stale;
  private boolean olderActivity;
  private long revision;
  private boolean hide;
  private String message = "";
  private Tone messageTone = Tone.GOOD;
  private String scanPurpose;
  private EditText scannedRecipient;
  private byte[] exportBuffer;
  private LinearLayout body;
  private TextView messageView;
  private ScrollView walletScroll;
  private ActivityResultLauncher<Intent> scanner;
  private ActivityResultLauncher<String> permission;
  private ActivityResultLauncher<String> restoreFile;
  private ActivityResultLauncher<String> saveFile;

  @Override public void onCreate(Bundle state) {
    super.onCreate(state);
    getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
    network = getPreferences(MODE_PRIVATE).getString("network", "regtest");
    if (!Arrays.asList(NETWORKS).contains(network)) network = "regtest";
    hide = getPreferences(MODE_PRIVATE).getBoolean("hide", false);
    scanner = registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
      Intent data = result.getData();
      if (data == null || !data.hasExtra("value")) return;
      String text = data.getStringExtra("value");
      if (text == null || text.length() > 2400) return;
      if ("pairing".equals(scanPurpose)) previewPairing(text);
      else if (scannedRecipient != null) {
        EditText target = scannedRecipient;
        // The scan fills a field. Only the explicit review action can prepare a payment.
        work(() -> call(command("validate-address", "address", text), EMPTY),
            value -> target.setText(value.optString("address")), false);
      }
    });
    permission = registerForActivityResult(new ActivityResultContracts.RequestPermission(), allowed -> {
      if (allowed) startScanner();
      else showMessage("Camera access was declined. You can enter the details manually.", Tone.WARNING);
    });
    restoreFile = registerForActivityResult(new ActivityResultContracts.GetContent(), path -> {
      if (path != null) enterPassword("Restore encrypted backup", secret -> restore(path, secret));
    });
    saveFile = registerForActivityResult(new ActivityResultContracts.CreateDocument("application/octet-stream"), path -> {
      byte[] bytes = exportBuffer;
      exportBuffer = null;
      if (path == null || bytes == null) return;
      work(() -> {
        try (OutputStream out = getContentResolver().openOutputStream(path)) {
          if (out == null) throw new IllegalStateException("Could not open backup destination.");
          out.write(bytes);
        }
        return new JSONObject();
      }, ignored -> showMessage("Encrypted backup saved."), true);
    });
    render();
    openNetwork();
  }

  private void openNetwork() {
    String name = network;
    String root = getNoBackupFilesDir().getAbsolutePath();
    work(() -> {
      if (core != null) core.close();
      core = new RustBridge(root, name);
      return call(command("wallet"), EMPTY);
    }, value -> {
      wallet = value; balance = new JSONObject(); history = new JSONObject();
      stale = false; olderActivity = false;
      scheduleRefresh(0);
    }, true);
  }

  private static JSONObject command(String operation, String... fields) throws Exception {
    JSONObject value = new JSONObject().put("op", operation);
    for (int i = 0; i < fields.length; i += 2)
      value.put(fields[i], fields[i + 1] == null ? JSONObject.NULL : fields[i + 1]);
    return value;
  }

  private JSONObject call(JSONObject value, byte[] password) throws Exception {
    if (core == null) throw new IllegalStateException("Wallet is unavailable.");
    return core.call(value, password);
  }

  private void work(Callable<JSONObject> operation, Consumer<JSONObject> done, boolean redraw) {
    if (busy || closed) return;
    revision++;
    busy = true;
    worker.execute(() -> {
      try {
        JSONObject result = operation.call();
        runOnUiThread(() -> {
          if (closed) return;
          busy = false;
          message = "";
          updateMessage();
          done.accept(result);
          if (redraw) render();
        });
      } catch (Exception error) {
        runOnUiThread(() -> {
          if (closed) return;
          busy = false;
          showMessage(explain(error.getMessage()), Tone.ERROR);
        });
      }
    });
  }

  @Override protected void onResume() {
    super.onResume();
    foreground = true;
    scheduleRefresh(0);
  }

  @Override protected void onPause() {
    foreground = false;
    revision++;
    main.removeCallbacks(refresh);
    super.onPause();
  }

  private void scheduleRefresh(long delay) {
    main.removeCallbacks(refresh);
    if (foreground && !closed) main.postDelayed(refresh, delay);
  }

  private void refreshVisibleWallet() {
    if (!foreground || closed) return;
    if (busy || refreshing) { scheduleRefresh(REFRESH_MS); return; }
    if (wallet.isNull("endpoint") || wallet.isNull("address")
        || !("Wallet".equals(page) || "Activity".equals(page))) return;
    long requestRevision = revision;
    String requestPage = page;
    boolean includeActivity = "Activity".equals(page);
    refreshing = true;
    worker.execute(() -> {
      JSONObject reply = null;
      try {
        reply = call(command("wallet-view").put("history", includeActivity), EMPTY);
      } catch (Exception ignored) {
        // The visible stale state and backoff cover transient automatic read failures.
      }
      JSONObject result = reply;
      runOnUiThread(() -> {
        refreshing = false;
        if (closed || !foreground) return;
        if (requestRevision != revision || !requestPage.equals(page)) { scheduleRefresh(0); return; }
        boolean failed = result == null;
        boolean changed = stale != failed;
        stale = failed;
        if (!failed) {
          JSONObject nextBalance = result.optJSONObject("balance");
          JSONObject nextHistory = result.optJSONObject("history");
          if (nextBalance != null && !nextBalance.toString().equals(balance.toString())) {
            balance = nextBalance;
            changed = true;
          }
          if (nextHistory != null && (!olderActivity || !nextHistory.optString("tip").equals(history.optString("tip")))
              && !nextHistory.toString().equals(history.toString())) {
            history = nextHistory;
            olderActivity = false;
            changed = true;
          }
        }
        if (changed) {
          int scrollY = walletScroll == null ? 0 : walletScroll.getScrollY();
          render();
          ScrollView current = walletScroll;
          current.post(() -> { if (walletScroll == current) current.scrollTo(0, scrollY); });
        }
        scheduleRefresh(failed ? RETRY_MS : REFRESH_MS);
      });
    });
  }

  private static String explain(String reason) {
    if (reason == null) return "The wallet could not finish this operation.";
    return switch (reason) {
      case "phone-not-paired", "phone-authentication", "phone-session-expired" ->
          "Pair again using a fresh invitation from your node.";
      case "phone-invitation-network", "wallet-format-network-kdf", "address-network" ->
          "This item belongs to a different network or uses an unsupported format.";
      case "phone-invitation-invalid", "phone-invitation-expired-or-clock" ->
          "This invitation expired or was already used. Create a new one.";
      case "phone-connect" -> "Could not reach the node. Check the address and the phone’s connection.";
      case "wallet-authentication-failed" -> "The wallet password did not unlock this backup.";
      case "insufficient-funds" -> "There are not enough spendable coins for this amount and fee.";
      case "tip-changed-retry" -> "The chain changed. Refresh and try again.";
      default -> "Operation failed. " + (reason.matches("^[a-z0-9-]{1,72}$") ? reason : "Check the wallet and node settings.");
    };
  }

  private void showMessage(String text) {
    showMessage(text, Tone.GOOD);
  }

  private void showMessage(String text, Tone tone) {
    message = text;
    messageTone = tone;
    updateMessage();
  }

  private void updateMessage() {
    if (messageView == null) return;
    messageView.setText(message);
    messageView.setTextColor(toneColor(messageTone));
    messageView.setVisibility(message.isEmpty() ? View.GONE : View.VISIBLE);
  }

  private boolean dark() {
    return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
        == Configuration.UI_MODE_NIGHT_YES;
  }

  private int toneColor(Tone tone) {
    return Color.parseColor(switch (tone) {
      case GOOD -> dark() ? "#8DE2BD" : "#187052";
      case WARNING -> dark() ? "#F6D383" : "#765200";
      case ERROR -> dark() ? "#FFACAB" : "#A33236";
    });
  }

  private void render() {
    boolean night = dark();
    int paper = Color.parseColor(night ? "#101D19" : "#F3F7F4");
    int text = Color.parseColor(night ? "#EFF8F3" : "#172823");
    int accent = Color.parseColor(night ? "#8DE2BD" : "#18765E");
    ScrollView scroll = new ScrollView(this);
    walletScroll = scroll;
    scroll.setFillViewport(true);
    scroll.setBackgroundColor(paper);
    body = new LinearLayout(this);
    body.setOrientation(LinearLayout.VERTICAL);
    body.setPadding(dp(20), dp(20), dp(20), dp(26));
    scroll.addView(body);
    ViewCompat.setOnApplyWindowInsetsListener(scroll, (view, insets) -> {
      var offsets = insets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.ime());
      scroll.setPadding(offsets.left, offsets.top, offsets.right, offsets.bottom);
      return insets;
    });
    setContentView(scroll);
    label("Cairn", 32, accent, true);
    button(network.toUpperCase(java.util.Locale.ROOT), this::chooseNetwork);
    LinearLayout nav = new LinearLayout(this);
    for (String item : new String[]{"Wallet", "Send", "Activity", "Settings"}) {
      Button button = new Button(this);
      button.setText(item);
      button.setTextSize(12);
      button.setAllCaps(false);
      button.setPadding(0, 0, 0, 0);
      button.setOnClickListener(view -> { if (!busy) {
        page = item;
        render();
        scheduleRefresh(0);
      } });
      nav.addView(button, new LinearLayout.LayoutParams(0, dp(55), 1));
    }
    body.addView(nav);
    messageView = label("", 14, text, false);
    updateMessage();
    if (stale && ("Wallet".equals(page) || "Activity".equals(page)))
      label("Node unavailable. Showing the last update.", 14, toneColor(Tone.WARNING), false);
    switch (page) {
      case "Send" -> sendPage(text);
      case "Activity" -> activityPage(text);
      case "Settings" -> settings(text);
      default -> overview(text, accent, night);
    }
  }

  private void chooseNetwork() {
    if (busy) return;
    new AlertDialog.Builder(this).setTitle("Choose wallet network")
        .setItems(NETWORKS, (dialog, selected) -> {
          if (network.equals(NETWORKS[selected])) return;
          network = NETWORKS[selected];
          getPreferences(MODE_PRIVATE).edit().putString("network", network).apply();
          message = "";
          wallet = new JSONObject();
          balance = new JSONObject();
          history = new JSONObject();
          render();
          openNetwork();
        }).show();
  }

  private void overview(int text, int accent, boolean night) {
    String address = wallet.isNull("address") ? "" : wallet.optString("address", "");
    label("Spendable", 15, text, false);
    TextView total = label(hide ? "••••••" : units(balance.optString("spendable")), 29, accent, true);
    total.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
    GradientDrawable panel = new GradientDrawable();
    panel.setColor(Color.parseColor(night ? "#1C3028" : "#E0EEE6"));
    panel.setCornerRadius(dp(16));
    total.setBackground(panel);
    total.setPadding(dp(16), dp(18), dp(16), dp(18));
    if (!hide && balance.has("spendable")) {
      label("Pending " + units(balance.optString("unconfirmed")), 14, toneColor(Tone.WARNING), false);
      label("Immature " + units(balance.optString("immature")), 14, toneColor(Tone.WARNING), false);
    }
    button("Refresh balance", () -> work(() -> call(command("balance"), EMPTY), value -> balance = value, true));
    if (address.isEmpty()) {
      button("Create wallet", () -> enterPassword("Create wallet", secret ->
          work(() -> call(command("create"), secret), value -> openNetwork(), true)));
      button("Restore encrypted backup", () -> restoreFile.launch("*/*"));
      return;
    }
    label("Receive CRN", 20, text, true);
    TextView pub = label(address, 13, text, false);
    pub.setTypeface(Typeface.MONOSPACE);
    pub.setTextIsSelectable(true);
    button("Copy receiving address", () -> {
      getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Cairn address", address));
      showMessage("Address copied.");
    });
    button("Show receiving QR", () -> showAddressQr(address));
  }

  private void showAddressQr(String address) {
    try {
      var grid = new QRCodeWriter().encode(address, BarcodeFormat.QR_CODE, 500, 500);
      int size = grid.getWidth();
      int[] pixels = new int[size * size];
      for (int y = 0; y < size; y++)
        for (int x = 0; x < size; x++) pixels[y * size + x] = grid.get(x, y) ? Color.BLACK : Color.WHITE;
      ImageView view = new ImageView(this);
      view.setAdjustViewBounds(true);
      view.setContentDescription("Receiving address QR code");
      view.setImageBitmap(Bitmap.createBitmap(pixels, size, size, Bitmap.Config.ARGB_8888));
      new AlertDialog.Builder(this).setTitle("Receiving address").setView(view)
          .setPositiveButton("Done", (dialog, ignored) -> {}).show();
    } catch (Exception error) {
      showMessage("QR code is unavailable.", Tone.ERROR);
    }
  }

  private void sendPage(int color) {
    label("Send CRN", 22, color, true);
    EditText recipient = entry("Receiving address", InputType.TYPE_CLASS_TEXT);
    body.addView(recipient);
    scannedRecipient = recipient;
    button("Scan address", () -> scan("address"));
    EditText amount = entry("Amount in CRN", InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
    body.addView(amount);
    button("Review transfer", () -> {
      String to = recipient.getText().toString().trim();
      String total = amount.getText().toString().trim();
      work(() -> call(command("prepare", "address", to, "amount", total), EMPTY), this::review, false);
    });
  }

  private void review(JSONObject value) {
    String displayed = value.optString("network").toUpperCase(java.util.Locale.ROOT)
        + "\n" + units(value.optString("amount")) + "\nFee " + units(value.optString("fee"))
        + "\n\n" + value.optString("address");
    AlertDialog dialog = new AlertDialog.Builder(this).setTitle("Review and authorize transfer")
        .setMessage(displayed).setNegativeButton("Cancel", (d, w) -> cancelPayment())
        .setPositiveButton("Enter wallet password", (d, w) -> enterPassword("Authorize transfer", secret ->
            work(() -> call(command("send", "approval", value.optString("approval")), secret),
                result -> { showMessage((result.optBoolean("uncertain")
                    ? "Broadcast outcome uncertain. Saved transaction " : "Broadcast transaction ")
                    + result.optString("txid"), result.optBoolean("uncertain") ? Tone.WARNING : Tone.GOOD);
                    scheduleRefresh(0);
                }, false)))
        .create();
    dialog.setOnCancelListener(ignored -> cancelPayment());
    dialog.show();
  }

  private void cancelPayment() {
    work(() -> call(command("cancel"), EMPTY), ignored -> {}, false);
  }

  private void activityPage(int color) {
    label("Confirmed activity", 22, color, true);
    button("Refresh history", () -> history(null, null));
    JSONArray entries = history.optJSONArray("entries");
    if (entries != null) {
      if (entries.length() == 0) label("No confirmed transactions.", 14, color, false);
      for (int i = 0; i < entries.length(); i++) {
        JSONObject entry = entries.optJSONObject(i);
        if (entry == null) continue;
        String net = entry.optString("net");
        String kind = entry.optBoolean("coinbase") ? "Mining reward" : net.startsWith("-") ? "Sent" : "Received";
        label(hide ? kind : kind + "  " + units(net), 17,
            toneColor(net.startsWith("-") ? Tone.ERROR : Tone.GOOD), true);
        label(entry.optInt("confirmations") + " confirmations", 13, color, false);
        label(entry.optString("txid"), 12, color, false).setTextIsSelectable(true);
      }
    }
    if (!history.isNull("cursor")) {
      button("Older activity", () -> history(history.optString("cursor"), history.optString("tip")));
    }
  }

  private void history(String cursor, String tip) {
    work(() -> call(command("history", "cursor", cursor, "tip", tip), EMPTY), value -> {
      history = value;
      olderActivity = cursor != null;
    }, true);
  }

  private void settings(int color) {
    label("Connection", 22, color, true);
    label(wallet.isNull("endpoint") ? "No node paired" : wallet.optString("endpoint"), 15,
        toneColor(wallet.isNull("endpoint") ? Tone.WARNING : Tone.GOOD), false);
    button("Scan desktop invitation", () -> scan("pairing"));
    button("Enter invitation", () -> {
      EditText field = entry("Cairn invitation", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
      new AlertDialog.Builder(this).setTitle("Pair with a node").setView(field)
          .setNegativeButton("Cancel", (dialog, ignored) -> field.getText().clear())
          .setPositiveButton("Review invitation", (dialog, ignored) -> {
            String value = field.getText().toString().trim();
            field.getText().clear();
            previewPairing(value);
          }).show();
    });
    if (wallet.has("endpoint") && !wallet.isNull("endpoint")) button("Disconnect this phone", () ->
        work(() -> call(command("disconnect"), EMPTY), value -> { openNetwork(); }, true));
    label("Wallet and display", 22, color, true);
    button("Save encrypted backup", () -> work(() -> call(command("backup"), EMPTY), value -> {
      exportBuffer = android.util.Base64.decode(value.optString("envelope"), android.util.Base64.DEFAULT);
      saveFile.launch("cairn-" + network + ".wallet");
    }, false));
    button(hide ? "Show balances" : "Hide balances", () -> {
      hide = !hide;
      getPreferences(MODE_PRIVATE).edit().putBoolean("hide", hide).apply();
      render();
    });
    button("Appearance", () -> new AlertDialog.Builder(this).setTitle("Appearance")
        .setItems(new String[]{"System", "Light", "Dark"}, (dialog, index) -> {
          int[] modes = {AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM, AppCompatDelegate.MODE_NIGHT_NO, AppCompatDelegate.MODE_NIGHT_YES};
          AppCompatDelegate.setDefaultNightMode(modes[index]);
        }).show());
  }

  private void previewPairing(String invite) {
    work(() -> call(command("inspect-invitation", "invitation", invite), EMPTY), info -> {
      String caption = info.optString("address") + "\n"
          + info.optString("network").toUpperCase(java.util.Locale.ROOT)
          + "\n\nOnly continue if this invitation came from a node you trust.";
      new AlertDialog.Builder(this).setTitle("Pair this phone").setMessage(caption)
          .setNegativeButton("Cancel", (dialog, ignored) -> {})
          .setPositiveButton("Pair", (dialog, ignored) ->
              work(() -> call(command("pair", "invitation", invite), EMPTY), value -> openNetwork(), true))
          .show();
    }, false);
  }

  private void scan(String purpose) {
    scanPurpose = purpose;
    if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) startScanner();
    else permission.launch(Manifest.permission.CAMERA);
  }

  private void startScanner() {
    scanner.launch(new Intent(this, QRScanActivity.class).putExtra("purpose", scanPurpose));
  }

  private void restore(Uri path, byte[] secret) {
    work(() -> {
      try (InputStream input = getContentResolver().openInputStream(path)) {
        if (input == null) throw new IllegalStateException("Could not open backup.");
        byte[] bytes = new byte[4097];
        int count = 0;
        while (count < bytes.length) {
          int read = input.read(bytes, count, bytes.length - count);
          if (read <= 0) break;
          count += read;
        }
        if (count > 4096) throw new IllegalArgumentException("wallet-size");
        String envelope = android.util.Base64.encodeToString(bytes, 0, count, android.util.Base64.NO_WRAP);
        return call(command("restore", "envelope", envelope), secret);
      } finally { Arrays.fill(secret, (byte) 0); }
    }, value -> openNetwork(), true);
  }

  private void enterPassword(String title, Consumer<byte[]> accept) {
    EditText field = entry("Wallet password", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
    AlertDialog dialog = new AlertDialog.Builder(this).setTitle(title).setView(field)
        .setNegativeButton("Cancel", (d, ignored) -> clearPassword(field))
        .setPositiveButton("Continue", (d, ignored) -> {
          if (busy) { clearPassword(field); return; }
          char[] chars = new char[field.length()];
          field.getText().getChars(0, chars.length, chars, 0);
          clearPassword(field);
          var encoded = StandardCharsets.UTF_8.encode(CharBuffer.wrap(chars));
          Arrays.fill(chars, '\0');
          byte[] bytes = new byte[encoded.remaining()];
          encoded.get(bytes);
          if (encoded.hasArray()) Arrays.fill(encoded.array(), (byte) 0);
          accept.accept(bytes);
        }).create();
    dialog.setOnCancelListener(ignored -> clearPassword(field));
    dialog.show();
  }

  private static void clearPassword(EditText field) { if (field != null) field.getText().clear(); }

  private TextView label(String value, int size, int color, boolean bold) {
    TextView view = new TextView(this);
    view.setText(value);
    view.setTextSize(size);
    view.setTextColor(color);
    if (bold) view.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
    view.setPadding(0, dp(8), 0, dp(8));
    body.addView(view);
    return view;
  }

  private void button(String title, Runnable action) {
    Button button = new Button(this);
    button.setText(title);
    button.setAllCaps(false);
    button.setMinHeight(dp(49));
    button.setOnClickListener(view -> { if (!busy) action.run(); });
    body.addView(button);
  }

  private EditText entry(String hint, int inputType) {
    EditText field = new EditText(this);
    field.setHint(hint);
    field.setInputType(inputType);
    field.setSaveEnabled(false);
    field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
    field.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(2400)});
    return field;
  }

  private int dp(int value) { return Math.round(getResources().getDisplayMetrics().density * value); }

  private static String units(String grains) {
    if (grains == null || grains.isEmpty()) return "—";
    try {
      return new java.math.BigDecimal(grains).movePointLeft(8).stripTrailingZeros().toPlainString() + "\u00a0CRN";
    } catch (NumberFormatException error) { return "—"; }
  }

  @Override protected void onDestroy() {
    closed = true;
    main.removeCallbacks(refresh);
    worker.execute(() -> { if (core != null) core.close(); });
    worker.shutdown();
    super.onDestroy();
  }
}
