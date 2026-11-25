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
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Spannable;
import android.text.SpannableString;
import android.text.InputType;
import android.text.Editable;
import android.text.TextWatcher;
import android.text.style.ForegroundColorSpan;
import android.text.style.RelativeSizeSpan;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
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
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import com.google.zxing.BarcodeFormat;
import com.google.zxing.qrcode.QRCodeWriter;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Locale;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;
import org.cairn.wallet.WalletStyle.Mark;
import org.cairn.wallet.WalletStyle.Palette;

public final class WalletActivity extends AppCompatActivity {
  private static final String[] NETWORKS = {"regtest", "testnet", "mainnet"};
  private static final byte[] EMPTY = new byte[0];
  private static final long REFRESH_MS = 4_000;
  private static final long RETRY_MS = 12_000;
  private enum Tone { GOOD, WARNING, ERROR }
  private static final String[] PAGES = {"Wallet", "Send", "Receive", "Activity", "Settings"};
  private static final String[] PAGE_LABELS = {"Wallet", "Send CRN", "Receive CRN", "Activity", "Settings"};
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private final Handler main = new Handler(Looper.getMainLooper());
  private final Runnable refresh = this::refreshVisibleWallet;
  private final androidx.activity.OnBackPressedCallback goHome =
      new androidx.activity.OnBackPressedCallback(false) {
        @Override public void handleOnBackPressed() { select("Wallet"); }
      };
  private final Runnable clearNotice = () -> { message = ""; updateMessage(); };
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
  private Typeface regular;
  private Typeface semibold;
  private Palette palette;
  private AlertDialog passwordDialog;
  private long lockNoticeUntil;
  private boolean lockNoticeLocked;
  private ActivityResultLauncher<Intent> scanner;
  private ActivityResultLauncher<String> permission;
  private ActivityResultLauncher<String> restoreFile;
  private ActivityResultLauncher<String> saveFile;

  @Override public void onCreate(Bundle state) {
    super.onCreate(state);
    getOnBackPressedDispatcher().addCallback(this, goHome);
    getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
    WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
    getDelegate().setLocalNightMode(getPreferences(MODE_PRIVATE)
        .getInt("appearance", AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM));
    regular = Typeface.createFromAsset(getAssets(), "SourceSans3-Regular.ttf");
    semibold = Typeface.createFromAsset(getAssets(), "SourceSans3-Semibold.ttf");
    if (state != null && Arrays.asList(PAGES).contains(state.getString("page"))) {
      page = state.getString("page", "Wallet");
    }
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

  @Override protected void onSaveInstanceState(Bundle state) {
    state.putString("page", page);
    super.onSaveInstanceState(state);
  }

  private void openNetwork() {
    String name = network;
    String root = getNoBackupFilesDir().getAbsolutePath();
    work(() -> {
      if (core != null) core.close();
      core = new RustBridge(root, name);
      return call(command("wallet"), EMPTY);
    }, this::applyWallet, true);
  }

  private void applyWallet(JSONObject value) {
    boolean wasUnlocked = !walletAddress().isEmpty();
    wallet = value;
    boolean unlocked = !walletAddress().isEmpty();
    if (wasUnlocked != unlocked) markWalletTransition(!unlocked);
    balance = new JSONObject();
    history = new JSONObject();
    stale = false;
    olderActivity = false;
    scheduleRefresh(0);
  }

  private void markWalletTransition(boolean locked) {
    lockNoticeLocked = locked;
    lockNoticeUntil = android.os.SystemClock.uptimeMillis() + 1_850;
  }

  private void unlockWallet() {
    if (!busy) enterPassword("Unlock wallet", secret ->
        work(() -> call(command("unlock"), secret), this::applyWallet, true));
  }

  private void lockWallet() {
    work(() -> call(command("lock"), EMPTY), this::applyWallet, true);
  }

  private JSONObject updateConnection(JSONObject request) throws Exception {
    call(request, EMPTY);
    return call(command("wallet"), EMPTY);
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
    if (passwordDialog != null) passwordDialog.dismiss();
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
      case "phone-route-unreachable" -> "Your phone has no route to the node. Check your network connection.";
      case "phone-port-refused" -> "The node refused the connection. Check that its wallet listener is running.";
      case "phone-resolve" -> "The node’s hostname could not be found.";
      case "phone-connect", "phone-connect-timeout", "phone-timeout" ->
          "Could not reach the node. Check the address and the phone’s connection.";
      case "phone-connection-save" -> "Reached the node, but couldn’t save the connection on this phone.";
      case "wallet-authentication-failed" -> "That password did not unlock the wallet.";
      case "wallet-locked" -> "Unlock your wallet to continue.";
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
    main.removeCallbacks(clearNotice);
    main.postDelayed(clearNotice, switch (tone) {
      case GOOD -> 5_000;
      case WARNING -> 8_000;
      case ERROR -> 12_000;
    });
  }

  private void updateMessage() {
    if (messageView == null) return;
    messageView.setText(message);
    messageView.setTextColor(toneColor(messageTone));
    int fill = switch (messageTone) {
      case GOOD -> palette.positiveBg();
      case WARNING -> palette.warningBg();
      case ERROR -> palette.errorBg();
    };
    messageView.setBackground(WalletStyle.surface(fill, 0, dp(12), 0));
    messageView.setVisibility(message.isEmpty() ? View.GONE : View.VISIBLE);
  }

  private boolean dark() {
    return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
        == Configuration.UI_MODE_NIGHT_YES;
  }

  private int toneColor(Tone tone) {
    return switch (tone) {
      case GOOD -> palette.green();
      case WARNING -> palette.amber();
      case ERROR -> palette.red();
    };
  }

  private void render() {
    goHome.setEnabled(!"Wallet".equals(page));
    palette = WalletStyle.palette(dark());
    LinearLayout shell = stack();
    shell.setBackgroundColor(palette.canvas());
    shell.addView(header());
    addLockFeedback(shell);
    ScrollView scroll = new ScrollView(this);
    walletScroll = scroll;
    scroll.setFillViewport(true);
    scroll.setVerticalScrollBarEnabled(false);
    FrameLayout content = new FrameLayout(this);
    body = stack();
    body.setPadding(dp(16), dp(14), dp(16), dp(20));
    content.addView(body, new FrameLayout.LayoutParams(contentWidth(),
        FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP | Gravity.CENTER_HORIZONTAL));
    scroll.addView(content);
    shell.addView(scroll, new LinearLayout.LayoutParams(
        LinearLayout.LayoutParams.MATCH_PARENT, 0, 1));

    messageView = text("", 15, palette.text(), false);
    messageView.setPadding(dp(12), dp(8), dp(12), dp(8));
    messageView.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    LinearLayout.LayoutParams notice = matchWidth();
    notice.setMargins(dp(16), dp(4), dp(16), dp(6));
    shell.addView(messageView, notice);
    updateMessage();
    shell.addView(shortcutsFooter());
    ViewCompat.setOnApplyWindowInsetsListener(shell, (view, insets) -> {
      var safe = insets.getInsets(WindowInsetsCompat.Type.systemBars()
          | WindowInsetsCompat.Type.displayCutout());
      var offsets = insets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.ime());
      view.setPadding(safe.left, safe.top, safe.right, Math.max(safe.bottom, offsets.bottom));
      return insets;
    });
    setContentView(shell);
    WindowCompat.getInsetsController(getWindow(), shell).setAppearanceLightStatusBars(!dark());
    WindowCompat.getInsetsController(getWindow(), shell).setAppearanceLightNavigationBars(!dark());
    ViewCompat.requestApplyInsets(shell);
    if (!"Wallet".equals(page)) {
      TextView heading = label(PAGE_LABELS[Arrays.asList(PAGES).indexOf(page)], 32, palette.text(), true);
      heading.setPadding(0, 0, 0, dp(10));
      heading.setAccessibilityHeading(true);
    }
    if (stale && ("Wallet".equals(page) || "Activity".equals(page))) {
      TextView warning = label("Node unavailable. Showing the last update.", 14, palette.amber(), false);
      warning.setBackground(WalletStyle.surface(palette.warningBg(), 0, dp(10), 0));
      warning.setPadding(dp(12), dp(8), dp(12), dp(8));
    }
    switch (page) {

      case "Send" -> sendPage();
      case "Receive" -> receivePage();
      case "Activity" -> activityPage();
      case "Settings" -> settings();
      default -> overview();
    }
  }

  private FrameLayout header() {
    FrameLayout frame = new FrameLayout(this);
    frame.setBackgroundColor(palette.surface());
    LinearLayout row = row();
    row.setPadding(dp(14), dp(6), dp(12), dp(6));

    ImageView mountain = new ImageView(this);
    mountain.setImageResource(dark() ? R.drawable.cairn_mark_night : R.drawable.cairn_mark);
    mountain.setScaleType(ImageView.ScaleType.FIT_CENTER);
    mountain.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    row.addView(mountain, new LinearLayout.LayoutParams(dp(49), dp(34)));
    TextView brand = text("Cairn", 25, palette.text(), true);
    brand.setPadding(dp(5), 0, 0, 0);
    brand.setMaxLines(1);
    row.addView(brand, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    Button networks = action(network.substring(0, 1).toUpperCase(Locale.ROOT) + network.substring(1),
        false, this::chooseNetwork);
    networks.setTextColor(palette.purple());
    networks.setBackground(WalletStyle.control(palette.surface(), palette.line(), palette.purple(), 0, dp(1)));
    networks.setPadding(dp(11), 0, dp(11), 0);
    row.addView(networks);
    FrameLayout theme = iconControl(dark() ? Mark.SUN : Mark.MOON, "Appearance", this::chooseAppearance);
    LinearLayout.LayoutParams tool = new LinearLayout.LayoutParams(dp(44), dp(48));
    tool.leftMargin = dp(5);
    row.addView(theme, tool);
    frame.addView(row, new FrameLayout.LayoutParams(contentWidth(),
        FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER_HORIZONTAL));
    View separator = new View(this);
    separator.setBackgroundColor(palette.line());
    frame.addView(separator, new FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(1), Gravity.BOTTOM));
    return frame;
  }

  private FrameLayout shortcutsFooter() {
    FrameLayout bar = new FrameLayout(this);
    bar.setBackgroundColor(palette.surface());
    View rule = new View(this);
    rule.setBackgroundColor(palette.line());
    bar.addView(rule, new FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, dp(1)));
    Button menu = action("Shortcuts", false, this::showShortcuts);
    FrameLayout.LayoutParams placement = new FrameLayout.LayoutParams(
        FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER);
    placement.setMargins(dp(18), dp(7), dp(18), dp(7));
    bar.addView(menu, placement);
    return bar;
  }

  private void showShortcuts() {
    String[] labels = {"Wallet overview", "Send CRN", "Receive CRN", "Activity", "Wallet settings"};
    AlertDialog sheet = new AlertDialog.Builder(this).setTitle("Shortcuts")
        .setItems(labels, (dialog, selected) -> select(PAGES[selected]))
        .setNegativeButton("Close", null).show();
    Window window = sheet.getWindow();
    if (window != null) {
      window.setGravity(Gravity.BOTTOM);
      int width = Math.min(getResources().getDisplayMetrics().widthPixels - dp(24), dp(616));
      window.setLayout(width, WindowManager.LayoutParams.WRAP_CONTENT);
      window.setBackgroundDrawable(WalletStyle.surface(palette.surface(), palette.line(), dp(12), dp(1)));
    }
  }

  private void select(String target) {
    if (busy || target.equals(page)) return;
    page = target;
    render();
    scheduleRefresh(0);
  }

  private void chooseNetwork() {
    if (busy) return;
    AlertDialog picker = new AlertDialog.Builder(this).setTitle("Choose wallet network")
        .setItems(NETWORKS, (dialog, selected) -> {
          if (network.equals(NETWORKS[selected])) return;
          if (!walletAddress().isEmpty()) markWalletTransition(true);
          network = NETWORKS[selected];
          getPreferences(MODE_PRIVATE).edit().putString("network", network).apply();
          message = "";
          wallet = new JSONObject();
          balance = new JSONObject();
          history = new JSONObject();
          render();
          openNetwork();
        }).show();
    if (picker.getWindow() != null) picker.getWindow().setBackgroundDrawable(
        WalletStyle.surface(palette.surface(), palette.line(), 0, dp(1)));
  }

  private String walletAddress() {
    return wallet.isNull("address") ? "" : wallet.optString("address", "");
  }

  private void overview() {
    boolean hasWallet = !walletAddress().isEmpty();
    WalletStyle.Portfolio colors = WalletStyle.portfolio(dark());
    LinearLayout portfolio = stack();
    portfolio.setBackground(WalletStyle.surface(colors.surface(), colors.border(), 0, dp(1)));
    portfolio.setPadding(dp(20), dp(17), dp(20), dp(21));
    TextView account = text("Your wallet", 28, colors.text(), true);
    account.setAccessibilityHeading(true);
    portfolio.addView(account, matchWidth());
    LinearLayout heading = row();
    TextView caption = text(hasWallet ? "Spendable balance" : "Wallet access", 16, colors.muted(), true);
    caption.setMinimumHeight(dp(40));
    caption.setGravity(Gravity.CENTER_VERTICAL);
    heading.addView(caption, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    if (hasWallet) {
      FrameLayout eye = iconControl(hide ? Mark.HIDDEN : Mark.EYE, hide ? "Show balances" : "Hide balances",
          this::toggleBalanceVisibility);
      eye.setBackground(WalletStyle.control(palette.soft(), 0, palette.purple(), 0, 0));
      heading.addView(eye, new LinearLayout.LayoutParams(dp(44), dp(44)));
    }
    portfolio.addView(heading);
    if (hasWallet) {
      balanceAmount(portfolio, balance.optString("spendable"), colors.amount(), colors.text(), colors.muted(), true);
      portfolio.addView(text(wallet.isNull("endpoint") ? "Pair a node to load your balance" : "Available to send",
          15, colors.muted(), false));

    } else {
      boolean saved = wallet.optBoolean("hasWallet");
      portfolio.addView(text(saved ? "Wallet locked" : "Set up your wallet", 29, colors.text(), true));
      portfolio.addView(text(saved ? "Unlock to view balances, receive CRN or send a payment."
          : "Open a wallet on this network or restore your encrypted backup.", 15, colors.muted(), false));
      if (saved) {
        addBlock(portfolio, action("Unlock wallet", true, this::unlockWallet), 12);
      } else {
        buttonPair(portfolio, action("Create wallet", true, () -> enterPassword("Create wallet", secret ->
            work(() -> call(command("create"), secret), this::applyWallet, true))),
            action("Restore backup", false, () -> restoreFile.launch("*/*")));
      }
    }
    addBlock(body, portfolio, 0);
    shortcutRows();

    if (hasWallet) {
      LinearLayout funds = card();
      funds.addView(sectionTitle(Mark.ACTIVITY, "Funds breakdown"));
      balanceRow(funds, "Confirmed", "confirmed", palette.green());
      balanceRow(funds, "Unconfirmed", "unconfirmed", palette.amber());
      balanceRow(funds, "Awaiting maturity", "immature", palette.amber());
      balanceRow(funds, "Reserved", "reserved", palette.amber());
      addBlock(body, funds, 12);
    }
    LinearLayout node = card();
    boolean paired = !wallet.isNull("endpoint");
    LinearLayout connectionHeading = row();
    connectionHeading.addView(sectionTitle(Mark.NODE, "Your node"),
        new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    boolean connected = paired && !stale;
    TextView state = text(connected ? "Paired" : stale ? "Unavailable" : "Unpaired",
        13, connected ? palette.green() : palette.amber(), true);
    state.setPadding(dp(10), dp(6), dp(10), dp(6));
    state.setBackground(WalletStyle.surface(connected ? palette.positiveBg() : palette.warningBg(),
        0, dp(12), 0));
    connectionHeading.addView(state);
    node.addView(connectionHeading);
    if (paired) {
      node.addView(text(wallet.optString("endpoint"), 14, palette.muted(), false));
      if (hasWallet) addBlock(node, action("Refresh balance", false, () -> work(() -> call(command("balance"), EMPTY),
          value -> { balance = value; stale = false; }, true)), 8);
    } else {
      addBlock(node, action("Pair with a node", false, () -> select("Settings")), 8);
    }
    addBlock(body, node, 10);
  }

  private TextView balanceAmount(LinearLayout parent, String grains, int color, boolean large) {
    return balanceAmount(parent, grains, color, palette.text(), palette.muted(), large);
  }

  private TextView balanceAmount(LinearLayout parent, String grains, int color, int neutral, int unit, boolean large) {
    String value = hide ? "••••••" : decimalAmount(grains);
    int size = large ? 44 : 19;
    TextView amount = text(value, size, hide || "—".equals(value) ? neutral : color, true);
    if (!hide && !"—".equals(value)) {
      SpannableString formatted = new SpannableString(value + "\u00a0CRN");
      formatted.setSpan(new RelativeSizeSpan(large ? 0.44f : 0.68f), value.length(), formatted.length(),
          Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
      formatted.setSpan(new ForegroundColorSpan(unit), value.length(), formatted.length(),
          Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
      amount.setText(formatted);
    }
    amount.setMaxLines(1);
    amount.setAutoSizeTextTypeUniformWithConfiguration(large ? 19 : 9, size, 1,
        android.util.TypedValue.COMPLEX_UNIT_SP);
    amount.setHeight(dp(large ? 56 : 27));
    amount.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
    parent.addView(amount, matchWidth());
    return amount;
  }

  private void balanceRow(LinearLayout funds, String caption, String key, int positive) {
    View divider = new View(this);
    divider.setBackgroundColor(palette.line());
    LinearLayout.LayoutParams rule = new LinearLayout.LayoutParams(
        LinearLayout.LayoutParams.MATCH_PARENT, dp(1));
    rule.topMargin = dp(6);
    funds.addView(divider, rule);
    LinearLayout entry = row();
    entry.setPadding(0, dp(4), 0, 0);
    TextView description = text(caption, 15, palette.muted(), true);
    entry.addView(description, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 5));
    LinearLayout value = stack();
    value.setGravity(Gravity.END);
    balanceAmount(value, balance.optString(key), positive, false).setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
    entry.addView(value, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 7));
    funds.addView(entry, matchWidth());
  }

  private void shortcutRows() {
    LinearLayout first = row();
    first.setBaselineAligned(false);
    shortcut(first, Mark.SEND, "Send CRN", "Send", true, false);
    shortcut(first, Mark.RECEIVE, "Receive CRN", "Receive", false, true);
    addBlock(body, first, 13);
    LinearLayout second = row();
    second.setBaselineAligned(false);
    shortcut(second, Mark.ACTIVITY, "Activity", "Activity", false, false);
    shortcut(second, Mark.SETTINGS, "Wallet settings", "Settings", false, true);
    addBlock(body, second, 8);
  }

  private void shortcut(LinearLayout tray, Mark mark, String label, String target, boolean featured, boolean gap) {
    LinearLayout tile = stack();
    tile.setGravity(Gravity.CENTER);
    tile.setMinimumHeight(dp(94));
    int color = featured ? dark() ? 0xFFFFC494 : 0xFF813D10 : palette.purple();
    int fill = featured ? dark() ? 0xFF3A2B27 : 0xFFFFE9D8 : palette.surface();
    tile.setBackground(WalletStyle.control(fill, palette.line(), color, dp(12), dp(1)));
    FrameLayout symbol = new FrameLayout(this);
    symbol.setBackground(WalletStyle.surface(featured ? fill : palette.soft(), 0, dp(30), 0));
    symbol.addView(icon(mark, color, 25), new FrameLayout.LayoutParams(dp(25), dp(25), Gravity.CENTER));
    tile.addView(symbol, new LinearLayout.LayoutParams(dp(43), dp(43)));
    TextView title = text(label, 16, color, true);
    title.setGravity(Gravity.CENTER);
    title.setSingleLine(true);
    title.setAutoSizeTextTypeUniformWithConfiguration(11, 16, 1, android.util.TypedValue.COMPLEX_UNIT_SP);
    tile.addView(title, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(29)));
    title.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    tile.setContentDescription(label);
    tile.setFocusable(true);
    tile.setOnClickListener(view -> select(target));
    LinearLayout.LayoutParams placement = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1);
    if (gap) placement.leftMargin = dp(8);
    tray.addView(tile, placement);
  }

  private void walletAccess(LinearLayout panel, String lockedMessage, int gap) {
    boolean saved = wallet.optBoolean("hasWallet");
    panel.addView(text(saved ? lockedMessage : "Create or restore a wallet to get started.",
        15, palette.muted(), false));
    addBlock(panel, action(saved ? "Unlock wallet" : "Wallet setup", true,
        saved ? this::unlockWallet : () -> select("Wallet")), gap);
  }

  private void addLockFeedback(LinearLayout shell) {
    long remaining = lockNoticeUntil - android.os.SystemClock.uptimeMillis();
    if (remaining <= 0) return;
    LinearLayout contents = row();
    int ink = lockNoticeLocked ? palette.amber() : palette.green();
    contents.setPadding(dp(12), dp(6), dp(12), dp(6));
    contents.setBackground(WalletStyle.surface(lockNoticeLocked ? palette.warningBg() : palette.positiveBg(),
        palette.line(), 0, dp(1)));
    var motion = new WalletLockView(this, lockNoticeLocked, ink, 1_850 - remaining);
    contents.addView(motion, new LinearLayout.LayoutParams(dp(87), dp(44)));
    TextView caption = text(lockNoticeLocked ? "Wallet locked" : "Wallet unlocked", 16, ink, true);
    caption.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    contents.addView(caption, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    FrameLayout bar = new FrameLayout(this);
    bar.setPadding(dp(16), dp(5), dp(16), 0);
    bar.addView(contents, new FrameLayout.LayoutParams(contentWidth(),
        FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.CENTER_HORIZONTAL));
    shell.addView(bar);
    main.postDelayed(() -> {
      if (bar.isAttachedToWindow()) {
        bar.animate().alpha(0).setDuration(180).withEndAction(() -> bar.setVisibility(View.GONE)).start();
      }
    }, remaining);
  }

  private void receivePage() {
    String address = walletAddress();
    LinearLayout card = card();
    if (address.isEmpty()) {
      walletAccess(card, "Unlock your wallet to receive CRN.", 8);

      addBlock(body, card, 0);
      return;
    }
    card.addView(sectionTitle(Mark.RECEIVE, "Receiving address"));
    try {
      ImageView qr = addressQr(address);
      LinearLayout.LayoutParams frame = new LinearLayout.LayoutParams(dp(210), dp(210));
      frame.gravity = Gravity.CENTER_HORIZONTAL;
      frame.setMargins(0, dp(12), 0, dp(10));
      card.addView(qr, frame);
    } catch (Exception ignored) {
      card.addView(text("QR code is unavailable. You can still copy the address.", 14, palette.amber(), false));
    }
    TextView pub = text(address, 14, palette.text(), false);
    pub.setTypeface(Typeface.MONOSPACE);
    pub.setTextIsSelectable(true);
    pub.setBackground(WalletStyle.surface(palette.inset(), palette.line(), dp(10), dp(1)));
    pub.setPadding(dp(12), dp(10), dp(12), dp(10));
    addBlock(card, pub, 6);
    addBlock(card, action("Copy address", true, () -> {
      getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Cairn address", address));
      showMessage("Address copied.");
    }), 10);
    addBlock(body, card, 0);
  }

  private ImageView addressQr(String address) throws Exception {
    var grid = new QRCodeWriter().encode(address, BarcodeFormat.QR_CODE, 420, 420);
    int size = grid.getWidth();
    int[] pixels = new int[size * size];
    for (int y = 0; y < size; y++)
      for (int x = 0; x < size; x++) pixels[y * size + x] = grid.get(x, y) ? Color.BLACK : Color.WHITE;
    ImageView view = new ImageView(this);
    view.setBackgroundColor(Color.WHITE);
    view.setContentDescription("Receiving address QR code");
    view.setImageBitmap(Bitmap.createBitmap(pixels, size, size, Bitmap.Config.ARGB_8888));
    return view;
  }

  private void sendPage() {
    LinearLayout card = card();
    card.addView(sectionTitle(Mark.SEND, "New transfer"));
    if (walletAddress().isEmpty()) {
      walletAccess(card, "Unlock your wallet to send CRN.", 10);

      addBlock(body, card, 0);
      return;
    }
    if (!hide && balance.has("spendable")) {
      card.addView(text("Total spendable  " + units(balance.optString("spendable")), 14,
          stale ? palette.amber() : palette.green(), true));
    }
    EditText recipient = entry("Receiving address", InputType.TYPE_CLASS_TEXT);
    addBlock(card, recipient, 12);
    scannedRecipient = recipient;
    addBlock(card, action("Scan address", false, () -> scan("address")), 6);
    EditText amount = entry("Amount in CRN", InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
    addBlock(card, amount, 12);
    LinearLayout guidance = stack();
    guidance.setVisibility(View.GONE);
    guidance.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    guidance.setPadding(dp(12), dp(10), dp(12), dp(10));
    addBlock(card, guidance, 10);
    TextWatcher clearGuidance = new TextWatcher() {
      @Override public void beforeTextChanged(CharSequence text, int start, int count, int after) {}
      @Override public void onTextChanged(CharSequence text, int start, int before, int count) {
        guidance.setVisibility(View.GONE);
      }
      @Override public void afterTextChanged(Editable text) {}
    };
    recipient.addTextChangedListener(clearGuidance);
    amount.addTextChangedListener(clearGuidance);
    addBlock(card, action("Review transfer", true, () -> {
      String to = recipient.getText().toString().trim();
      String total = amount.getText().toString().trim();
      guidance.setVisibility(View.GONE);
      work(() -> call(command("prepare", "address", to, "amount", total), EMPTY), result -> {
        JSONObject funding = result.optJSONObject("funding");
        if (!"Send".equals(page) || scannedRecipient != recipient
            || !to.equals(recipient.getText().toString().trim())
            || !total.equals(amount.getText().toString().trim())) {
          if (result.has("approval")) cancelPayment();
        } else if (funding != null) {
          showFunding(guidance, funding);
        } else if (result.has("approval")) {
          review(result);
        }
      }, false);
    }), 10);
    addBlock(body, card, 0);
  }

  private void showFunding(LinearLayout panel, JSONObject funding) {
    boolean split = !funding.isNull("singlePayment");
    int ink = split ? palette.amber() : palette.red();
    panel.removeAllViews();
    panel.setBackground(WalletStyle.surface(split ? palette.warningBg() : palette.errorBg(), ink, 0, dp(1)));
    panel.addView(text(split ? "Split this payment" : "Too little available for this payment", 17, ink, true));
    String message;
    if (split) {
      message = "One payment can combine up to " + funding.optInt("maxInputs") + " outputs. "
          + (hide ? "" : "That covers " + units(funding.optString("singlePayment")) + " including the fee. ")
          + "Enter a smaller amount and let it confirm before sending the rest.";
    } else {
      message = hide ? "Enter a smaller amount or wait for pending funds to become available."
          : "This payment needs " + units(funding.optString("required")) + " including the fee. "
              + units(funding.optString("available")) + " is available for this payment.";
    }
    addBlock(panel, text(message, 15, palette.text(), false), 4);
    panel.setVisibility(View.VISIBLE);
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

  private void activityPage() {
    LinearLayout panel = card();
    panel.addView(sectionTitle(Mark.ACTIVITY, "Confirmed activity"));
    if (walletAddress().isEmpty()) {
      walletAccess(panel, "Unlock your wallet to view activity.", 8);
      addBlock(body, panel, 0);
      return;
    }
    addBlock(panel, action("Refresh history", false, () -> history(null, null)), 7);
    addBlock(body, panel, 0);
    JSONArray entries = history.optJSONArray("entries");
    if (entries == null || entries.length() == 0) {
      TextView empty = text(entries == null ? "Activity will appear here after it loads." : "No confirmed transactions.",
          15, palette.muted(), false);
      addBlock(panel, empty, 9);
      return;
    }
    for (int i = 0; i < entries.length(); i++) {
      JSONObject entry = entries.optJSONObject(i);
      if (entry == null) continue;
      String net = entry.optString("net");
      boolean outgoing = net.startsWith("-");
      boolean reward = entry.optBoolean("coinbase");
      String kind = reward ? "Mining reward" : outgoing ? "Sent" : "Received";
      int color = outgoing ? palette.red() : palette.green();
      LinearLayout item = card();
      item.addView(sectionTitle(reward ? Mark.REWARD : outgoing ? Mark.SEND : Mark.RECEIVE, kind));
      balanceAmount(item, net, color, false);
      int count = entry.optInt("confirmations");
      String prefix = entry.has("height") ? "Block #" + entry.optLong("height") + "  ·  " : "";
      item.addView(text(prefix + count + (count == 1 ? " confirmation" : " confirmations"),
          14, palette.muted(), false));
      String txid = entry.optString("txid");
      if (txid.length() == 64) {
        addBlock(item, text(txid.substring(0, 10) + "…" + txid.substring(56), 14,
            palette.muted(), false), 7);
        addBlock(item, action("Copy transaction ID", false, () -> {
          getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Cairn transaction", txid));
          showMessage("Transaction ID copied.");
        }), 5);
      }
      addBlock(body, item, 8);
    }
    if (!history.isNull("cursor")) {
      addBlock(body, action("Older activity", false,
          () -> history(history.optString("cursor"), history.optString("tip"))), 8);
    }
  }

  private void history(String cursor, String tip) {
    work(() -> call(command("history", "cursor", cursor, "tip", tip), EMPTY), value -> {
      history = value;
      olderActivity = cursor != null;
    }, true);
  }

  private void settings() {
    LinearLayout connection = card();
    connection.addView(sectionTitle(Mark.NODE, "Node connection"));
    connection.addView(text(wallet.isNull("endpoint") ? "No node paired" : wallet.optString("endpoint"), 15,
        toneColor(wallet.isNull("endpoint") ? Tone.WARNING : Tone.GOOD), false));
    addBlock(connection, action("Scan desktop QR", true, () -> scan("pairing")), 10);
    addBlock(connection, action("Enter invitation", false, () -> {
      EditText field = entry("Cairn invitation", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
      new AlertDialog.Builder(this).setTitle("Pair with a node").setView(field)
          .setNegativeButton("Cancel", (dialog, ignored) -> field.getText().clear())
          .setPositiveButton("Review invitation", (dialog, ignored) -> {
            String value = field.getText().toString().trim();
            field.getText().clear();
            previewPairing(value);
          }).show();
    }), 6);
    if (!wallet.isNull("endpoint")) {
      addBlock(connection, action("Disconnect this phone", false, () ->
          work(() -> updateConnection(command("disconnect")), this::applyWallet, true)), 6);
    }
    addBlock(body, connection, 0);
    LinearLayout preferences = card();
    preferences.addView(sectionTitle(Mark.SETTINGS, "Wallet security"));
    if (wallet.optBoolean("hasWallet")) {
      boolean locked = walletAddress().isEmpty();
      addBlock(preferences, action(locked ? "Unlock wallet" : "Lock wallet", locked,
          locked ? this::unlockWallet : this::lockWallet), 8);
    }
    if (!walletAddress().isEmpty()) {
      addBlock(preferences, action("Save encrypted backup", false, () -> work(() -> call(command("backup"), EMPTY), value -> {
      exportBuffer = android.util.Base64.decode(value.optString("envelope"), android.util.Base64.DEFAULT);
      saveFile.launch("cairn-" + network + ".wallet");
      }, false)), 8);
    }
    addBlock(body, preferences, 10);
    LinearLayout display = card();
    display.addView(sectionTitle(Mark.OVERVIEW, "Display"));
    addBlock(display, action(hide ? "Show balances" : "Hide balances", false, this::toggleBalanceVisibility), 6);
    addBlock(display, action("Appearance", false, this::chooseAppearance), 6);
    addBlock(body, display, 10);
  }

  private void toggleBalanceVisibility() {
    hide = !hide;
    getPreferences(MODE_PRIVATE).edit().putBoolean("hide", hide).apply();
    render();
  }

  private void chooseAppearance() {
    new AlertDialog.Builder(this).setTitle("Appearance")
        .setItems(new String[]{"System", "Light", "Dark"}, (dialog, index) -> {
          int[] modes = {AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM, AppCompatDelegate.MODE_NIGHT_NO, AppCompatDelegate.MODE_NIGHT_YES};
          getPreferences(MODE_PRIVATE).edit().putInt("appearance", modes[index]).apply();
          getDelegate().setLocalNightMode(modes[index]);
        }).show();
  }

  private void previewPairing(String invite) {
    work(() -> call(command("inspect-invitation", "invitation", invite), EMPTY), info -> {
      String caption = info.optString("address") + "\n"
          + info.optString("network").toUpperCase(java.util.Locale.ROOT)
          + "\n\nIdentity fingerprint\n" + info.optString("fingerprint")
          + "\n\nOnly continue if this invitation came from a node you trust.";
      new AlertDialog.Builder(this).setTitle("Pair this phone").setMessage(caption)
          .setNegativeButton("Cancel", (dialog, ignored) -> {})
          .setPositiveButton("Pair", (dialog, ignored) ->
              work(() -> updateConnection(command("pair", "invitation", invite)), this::applyWallet, true))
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
    }, this::applyWallet, true);
  }

  private void enterPassword(String title, Consumer<byte[]> accept) {
    EditText field = entry("Wallet password", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
    field.setSingleLine(true);
    field.setLongClickable(false);
    field.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(1024)});
    LinearLayout passwordRow = row();
    passwordRow.setPadding(dp(20), dp(14), dp(20), dp(8));
    passwordRow.addView(field, new LinearLayout.LayoutParams(0, dp(52), 1));
    FrameLayout visibility = new FrameLayout(this);
    visibility.setContentDescription("Show password");
    visibility.setFocusable(true);
    visibility.setBackground(WalletStyle.control(palette.soft(), 0, palette.purple(), dp(12), 0));
    View hiddenEye = new WalletStyle.Illustration(this, Mark.HIDDEN, palette.purple());
    View visibleEye = new WalletStyle.Illustration(this, Mark.EYE, palette.purple());
    FrameLayout.LayoutParams glyph = new FrameLayout.LayoutParams(dp(23), dp(23), Gravity.CENTER);
    visibility.addView(hiddenEye, glyph);
    visibility.addView(visibleEye, new FrameLayout.LayoutParams(dp(23), dp(23), Gravity.CENTER));
    visibleEye.setVisibility(View.INVISIBLE);
    LinearLayout.LayoutParams eyePlacement = new LinearLayout.LayoutParams(dp(50), dp(50));
    eyePlacement.leftMargin = dp(8);
    passwordRow.addView(visibility, eyePlacement);
    field.setTransformationMethod(android.text.method.PasswordTransformationMethod.getInstance());
    visibility.setOnClickListener(view -> {
      boolean reveal = field.getTransformationMethod() instanceof android.text.method.PasswordTransformationMethod;
      int selection = field.getSelectionEnd();
      field.setTransformationMethod(reveal ? null : android.text.method.PasswordTransformationMethod.getInstance());
      field.setSelection(selection < 0 ? field.length() : Math.min(selection, field.length()));
      hiddenEye.setVisibility(reveal ? View.INVISIBLE : View.VISIBLE);
      visibleEye.setVisibility(reveal ? View.VISIBLE : View.INVISIBLE);
      visibility.setContentDescription(reveal ? "Hide password" : "Show password");
    });
    AlertDialog dialog = new AlertDialog.Builder(this).setTitle(title).setView(passwordRow)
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
    dialog.setOnDismissListener(ignored -> {
      clearPassword(field);
      if (passwordDialog == dialog) passwordDialog = null;
    });
    if (dialog.getWindow() != null) dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
    passwordDialog = dialog;
    dialog.show();
  }

  private static void clearPassword(EditText field) { if (field != null) field.getText().clear(); }

  private TextView text(String value, int size, int color, boolean strong) {
    TextView view = new TextView(this);
    view.setText(value);
    view.setTextSize(size);
    view.setTextColor(color);
    view.setTypeface(strong ? semibold : regular);
    view.setIncludeFontPadding(false);
    return view;
  }

  private TextView label(String value, int size, int color, boolean strong) {
    TextView view = text(value, size, color, strong);
    view.setPadding(0, dp(7), 0, dp(11));
    body.addView(view);
    return view;
  }

  private Button action(String title, boolean primary, Runnable action) {
    Button button = new Button(this);
    button.setText(title);
    button.setAllCaps(false);
    button.setTextSize(16);
    button.setTypeface(semibold);
    button.setLetterSpacing(0);
    button.setMinWidth(0);
    button.setMinimumWidth(0);
    button.setMinHeight(dp(48));
    button.setPadding(dp(10), dp(6), dp(10), dp(6));
    button.setTextColor(primary ? Color.WHITE : palette.purple());
    button.setBackgroundTintList(null);
    button.setBackground(WalletStyle.control(primary ? palette.primary() : palette.surface(),
        palette.line(), primary ? Color.WHITE : palette.purple(), 0, primary ? 0 : dp(1)));
    button.setOnClickListener(view -> { if (!busy) action.run(); });
    return button;
  }

  private FrameLayout iconControl(Mark mark, String title, Runnable action) {
    FrameLayout touch = new FrameLayout(this);
    touch.setContentDescription(title);
    touch.setFocusable(true);
    touch.setBackground(WalletStyle.control(palette.soft(), 0, palette.purple(), dp(12), 0));
    touch.setOnClickListener(view -> { if (!busy) action.run(); });
    touch.addView(new WalletStyle.Illustration(this, mark, palette.purple()),
        new FrameLayout.LayoutParams(dp(22), dp(22), Gravity.CENTER));
    return touch;
  }

  private View icon(Mark mark, int ink, int size) {
    View icon = new WalletStyle.Illustration(this, mark, ink);
    icon.setLayoutParams(new LinearLayout.LayoutParams(dp(size), dp(size)));
    return icon;
  }

  private LinearLayout sectionTitle(Mark mark, String title) {
    LinearLayout row = row();
    FrameLayout badge = new FrameLayout(this);
    badge.setBackground(WalletStyle.surface(palette.soft(), 0, dp(10), 0));
    badge.addView(new WalletStyle.Illustration(this, mark, palette.purple()),
        new FrameLayout.LayoutParams(dp(19), dp(19), Gravity.CENTER));
    row.addView(badge, new LinearLayout.LayoutParams(dp(34), dp(34)));
    TextView heading = text(title, 18, palette.text(), true);
    heading.setPadding(dp(8), 0, 0, 0);
    row.addView(heading, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    row.setPadding(0, 0, 0, dp(5));
    return row;
  }

  private LinearLayout stack() {
    LinearLayout stack = new LinearLayout(this);
    stack.setOrientation(LinearLayout.VERTICAL);
    return stack;
  }

  private LinearLayout row() {
    LinearLayout row = new LinearLayout(this);
    row.setGravity(Gravity.CENTER_VERTICAL);
    return row;
  }

  private LinearLayout card() {
    LinearLayout card = stack();
    card.setBackground(WalletStyle.surface(palette.surface(), palette.line(), 0, dp(1)));
    card.setPadding(dp(13), dp(12), dp(13), dp(12));
    return card;
  }

  private LinearLayout.LayoutParams matchWidth() {
    return new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT,
        LinearLayout.LayoutParams.WRAP_CONTENT);
  }

  private int contentWidth() {
    return getResources().getConfiguration().screenWidthDp >= 648
        ? dp(616) : FrameLayout.LayoutParams.MATCH_PARENT;
  }

  private void addBlock(LinearLayout parent, View item, int gap) {
    LinearLayout.LayoutParams placement = matchWidth();
    placement.topMargin = dp(gap);
    parent.addView(item, placement);
  }

  private void buttonPair(LinearLayout parent, Button first, Button second) {
    LinearLayout actions = row();
    actions.setBaselineAligned(false);
    actions.addView(first, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    LinearLayout.LayoutParams placement = new LinearLayout.LayoutParams(0,
        LinearLayout.LayoutParams.WRAP_CONTENT, 1);
    placement.leftMargin = dp(8);
    actions.addView(second, placement);
    addBlock(parent, actions, 12);
  }

  private EditText entry(String hint, int inputType) {
    EditText field = new EditText(this);
    field.setHint(hint);
    field.setInputType(inputType);
    field.setTextColor(palette.text());
    field.setHintTextColor(palette.muted());
    field.setTypeface(regular);
    field.setMinimumHeight(dp(52));
    field.setPadding(dp(12), dp(10), dp(12), dp(10));
    field.setBackground(WalletStyle.surface(palette.inset(), palette.line(), 0, dp(1)));
    field.setSaveEnabled(false);
    field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
    field.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(2400)});
    return field;
  }

  private int dp(int value) { return Math.round(getResources().getDisplayMetrics().density * value); }

  private static String units(String grains) {
    String value = decimalAmount(grains);
    return "—".equals(value) ? value : value + "\u00a0CRN";
  }

  private static String decimalAmount(String grains) { return WalletStyle.amount(grains); }

  @Override protected void onDestroy() {
    closed = true;
    main.removeCallbacks(refresh);
    main.removeCallbacks(clearNotice);
    worker.execute(() -> { if (core != null) core.close(); });
    worker.shutdown();
    super.onDestroy();
  }
}
