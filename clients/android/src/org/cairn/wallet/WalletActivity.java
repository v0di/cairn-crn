package org.cairn.wallet;

import android.Manifest;
import android.animation.ValueAnimator;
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
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.activity.OnBackPressedCallback;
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
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.Arrays;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;
import static org.cairn.wallet.Surface.Role.*;

public final class WalletActivity extends AppCompatActivity {
    enum Page { HOME, ACTIVITY, WALLETS, SETTINGS, NETWORK, SEND, RECEIVE, SCAN, INBOX, SETUP, DETAILS }
    private static final String[] NETWORKS = {"regtest", "testnet", "mainnet"};
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final android.os.Handler main = new android.os.Handler(android.os.Looper.getMainLooper());
    private final Runnable refresh = () -> refreshView(false);
    private RustBridge bridge;
    private Surface ui;
    private LinearLayout content;
    private Page page = Page.HOME;
    private JSONObject wallet = new JSONObject();
    private JSONObject node = new JSONObject();
    private JSONObject report = new JSONObject();
    private JSONObject history = new JSONObject();
    private JSONObject inbox = new JSONObject();
    private JSONObject details;
    private JSONObject review;
    private JSONObject result;
    private JSONObject invitationInfo;
    private String invitation = "";
    private String inspected = "";
    private String network;
    private String recipient = "";
    private String amount = "";
    private String search = "";
    private int filter;
    private int generation;
    private long fetched;
    private boolean loaded;
    private boolean busy;
    private boolean running;
    private boolean closed;
    private boolean masking;
    private boolean updating;
    private boolean revealing;
    private boolean cameraUnavailable;
    private boolean pickingScanImage;
    private Boolean motion;
    private int animationId;
    private JSONObject authenticated;
    private String failure = "";
    private String notice = "";
    private String setup = "";
    private String nodeName = "";
    private Uri recovery;
    private byte[] export;
    private ScanSurface.Mode scanMode = ScanSurface.Mode.PAYMENT;
    private ActivityResultLauncher<String> cameraPermission;
    private ActivityResultLauncher<String[]> restoreFile;
    private ActivityResultLauncher<String[]> imageFile;
    private ActivityResultLauncher<String> backupFile;
    private AlertDialog credentialDialog;
    private final OnBackPressedCallback back = new OnBackPressedCallback(false) {
        @Override public void handleOnBackPressed() {
            navigate(switch (page) {
                case DETAILS -> Page.ACTIVITY;
                case SCAN -> scanMode == ScanSurface.Mode.PAYMENT ? Page.SEND : Page.NETWORK;
                case SETUP -> Page.WALLETS;
                default -> Page.HOME;
            });
        }
    };

    @Override public void onCreate(Bundle state) {
        getDelegate().setLocalNightMode(mode(getPreferences(MODE_PRIVATE).getString("appearance", "system")));
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        getOnBackPressedDispatcher().addCallback(this, back);
        network = getPreferences(MODE_PRIVATE).getString("network", "regtest");
        if (!Arrays.asList(NETWORKS).contains(network)) network = "regtest";
        masking = getPreferences(MODE_PRIVATE).getBoolean("mask", false);
        cameraPermission = registerForActivityResult(new ActivityResultContracts.RequestPermission(), allowed -> {
            if (page == Page.SCAN && !allowed) failure = "Camera access is off. Import a QR image or paste the decoded value.";
            if (page == Page.SCAN) render();
        });
        restoreFile = registerForActivityResult(new ActivityResultContracts.OpenDocument(), uri -> {
            if (uri != null) {
                recovery = uri;
                openSetup("restore");
            }
        });
        imageFile = registerForActivityResult(new ActivityResultContracts.OpenDocument(), uri -> {
            pickingScanImage = false;
            if (uri == null || page != Page.SCAN) return;
            run(() -> fields("decoded", "value", ScanSurface.readImage(getContentResolver(), uri)),
                    reply -> handleScan(reply.optString("value")));
        });
        backupFile = registerForActivityResult(new ActivityResultContracts.CreateDocument("application/octet-stream"), this::writeBackup);
        render();
        connect();
    }

    private static int mode(String value) {
        return switch (value) {
            case "light" -> AppCompatDelegate.MODE_NIGHT_NO;
            case "dark" -> AppCompatDelegate.MODE_NIGHT_YES;
            default -> AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM;
        };
    }

    private boolean dark() {
        return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
    }

    @Override protected void onResume() {
        super.onResume();
        running = true;
        schedule();
    }

    @Override protected void onStop() {
        running = false;
        main.removeCallbacks(refresh);
        if (credentialDialog != null) credentialDialog.dismiss();
        if (!pickingScanImage && (unlocked() || authenticated != null || "unlock".equals(setup))) lock(false);
        super.onStop();
    }

    @Override protected void onDestroy() {
        closed = true;
        main.removeCallbacksAndMessages(null);
        worker.execute(() -> { if (bridge != null) bridge.close(); });
        worker.shutdown();
        if (export != null) Arrays.fill(export, (byte) 0);
        super.onDestroy();
    }

    private static JSONObject fields(String operation, String key, Object value) throws Exception {
        return new JSONObject().put("op", operation).put(key, value);
    }

    private JSONObject request(String operation, byte[] secret, Object... pairs) throws Exception {
        if (bridge == null) {
            Arrays.fill(secret, (byte) 0);
            throw new IllegalStateException("workspace-unavailable");
        }
        JSONObject payload = new JSONObject().put("op", operation);
        for (int i = 0; i < pairs.length; i += 2) payload.put((String) pairs[i], pairs[i + 1]);
        return bridge.call(payload, secret);
    }

    private void call(String operation, Consumer<JSONObject> complete, Object... fields) {
        run(() -> request(operation, new byte[0], fields), complete);
    }

    private void protect(String operation, byte[] secret, Consumer<JSONObject> complete, Object... fields) {
        if (busy || closed) { Arrays.fill(secret, (byte) 0); return; }
        run(() -> {
            try { return request(operation, secret, fields); }
            finally { Arrays.fill(secret, (byte) 0); }
        }, complete);
    }

    private void run(Callable<JSONObject> task, Consumer<JSONObject> complete) {
        if (busy || closed) return;
        int stamp = generation;
        busy = true;
        failure = "";
        worker.execute(() -> {
            JSONObject answer = null;
            String error = "";
            try { answer = task.call(); }
            catch (Exception denied) { error = errorText(denied.getMessage()); }
            JSONObject reply = answer;
            String message = error;
            main.post(() -> {
                if (closed || stamp != generation) return;
                busy = false;
                if (reply == null) {
                    failure = message;
                    if ("unlock".equals(setup)) setup = "";
                } else complete.accept(reply);
                render();
                schedule();
            });
        });
    }

    private void connect() {
        String root = getNoBackupFilesDir().getAbsolutePath();
        String scope = network;
        run(() -> {
            if (bridge != null) bridge.close();
            bridge = new RustBridge(root, scope);
            return request("workspace", new byte[0]);
        }, this::applyWallet);
    }

    private void applyWallet(JSONObject value) {
        wallet = value;
        loaded = true;
        wipeViews();
    }

    private void wipeViews() {
        report = new JSONObject();
        history = new JSONObject();
        details = null;
        review = null;
        result = null;
        recipient = "";
        amount = "";
        search = "";
        fetched = 0;
    }

    private void lock(boolean animate) {
        generation++;
        int stamp = generation;
        busy = false;
        updating = false;
        authenticated = null;
        wallet.remove("address");
        try { wallet.put("locked", true); } catch (Exception ignored) { }
        wipeViews();
        page = Page.HOME;
        setup = "";
        motion = null;
        if (animate && ValueAnimator.areAnimatorsEnabled()) animate(false);
        worker.execute(() -> {
            try { if (bridge != null) request("lock", new byte[0]); }
            catch (Exception ignored) { }
            main.post(() -> { if (!closed && stamp == generation) schedule(); });
        });
        if (running) render();
    }

    private boolean unlocked() {
        return !wallet.optBoolean("locked", true) && wallet.opt("address") instanceof String && motion == null;
    }

    private void animate(boolean opening) {
        motion = opening;
        int active = ++animationId;
        main.postDelayed(() -> {
            if (active != animationId || closed) return;
            motion = null;
            if (opening && authenticated != null && running) {
                wallet = authenticated;
                authenticated = null;
                refreshView(true);
            }
            if (running) render();
        }, 760);
    }

    private void unlockedReply(JSONObject state) {
        setup = "";
        if (running && ValueAnimator.areAnimatorsEnabled()) {
            authenticated = state;
            animate(true);
        } else if (running) {
            wallet = state;
            refreshView(true);
        } else lock(false);
    }

    private void switchNetwork(String selected) {
        if (selected.equals(network) || busy) return;
        generation++;
        loaded = false;
        updating = false;
        motion = null;
        authenticated = null;
        wallet = new JSONObject();
        node = new JSONObject();
        invitation = ""; inspected = ""; invitationInfo = null;
        wipeViews();
        network = selected;
        page = Page.HOME;
        setup = "";
        getPreferences(MODE_PRIVATE).edit().putString("network", selected).apply();
        render();
        connect();
    }

    private void schedule() {
        main.removeCallbacks(refresh);
        if (running && !closed) main.postDelayed(refresh, 5000);
    }

    private void refreshView(boolean immediate) {
        if (!running || !unlocked() || busy || updating || wallet.isNull("endpoint")
                || !(page == Page.HOME || page == Page.ACTIVITY)) return;
        if (immediate) {
            call("wallet-view", this::updateBalance, "history", true);
            return;
        }
        updating = true;
        int stamp = generation;
        worker.execute(() -> {
            JSONObject answer = null;
            try { answer = request("wallet-view", new byte[0], "history", true); }
            catch (Exception ignored) { }
            JSONObject value = answer;
            main.post(() -> {
                if (closed || generation != stamp) return;
                updating = false;
                if (!running || !unlocked()) return;
                if (value == null) {
                    try { node.put("state", "disconnected"); } catch (Exception ignored) { }
                } else updateBalance(value);
                if (page == Page.HOME || page == Page.ACTIVITY) render();
                schedule();
            });
        });
    }

    private void updateBalance(JSONObject value) {
        report = value;
        JSONObject next = value.optJSONObject("history");
        if (next != null && !next.optString("tip").equals(history.optString("tip"))) history = next;
        fetched = Instant.now().getEpochSecond();
        try { node.put("state", "connected"); } catch (Exception ignored) { }
    }

    private void navigate(Page target) {
        if (busy) return;
        page = target;
        revealing = false;
        failure = "";
        if (target == Page.NETWORK) call("node-status", value -> node = value);
        if (target == Page.INBOX) call("notifications", value -> inbox = value);
        if (target == Page.ACTIVITY) refreshView(true);
        render();
    }

    private void render() {
        if (closed) return;
        ui = new Surface(this, dark());
        LinearLayout root = ui.stack();
        root.setBackgroundColor(ui.p.paper());
        root.addView(header());
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        FrameLayout viewport = new FrameLayout(this);
        content = ui.stack();
        content.setPadding(ui.dp(16), ui.dp(12), ui.dp(16), ui.dp(20));
        int limit = getResources().getConfiguration().screenWidthDp >= 676 ? ui.dp(640) : -1;
        viewport.addView(content, new FrameLayout.LayoutParams(limit, -2, Gravity.TOP | Gravity.CENTER_HORIZONTAL));
        scroll.addView(viewport);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        root.addView(tabs());
        ViewCompat.setOnApplyWindowInsetsListener(root, (view, insets) -> {
            var safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            var keyboard = insets.getInsets(WindowInsetsCompat.Type.ime());
            view.setPadding(safe.left, safe.top, safe.right, Math.max(safe.bottom, keyboard.bottom));
            return insets;
        });
        setContentView(root);
        WindowCompat.getInsetsController(getWindow(), root).setAppearanceLightStatusBars(!dark());
        WindowCompat.getInsetsController(getWindow(), root).setAppearanceLightNavigationBars(!dark());
        ViewCompat.requestApplyInsets(root);
        back.setEnabled(page != Page.HOME);
        if (!notice.isEmpty()) {
            TextView announcement = label(content, notice, 14, ui.p.accent(), true);
            announcement.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        }
        if (!loaded) {
            LinearLayout launch = ui.card();
            label(launch, "CAIRN", 28, ui.p.ink(), true);
            if (failure.isEmpty()) {
                label(launch, "Loading wallet workspace", 15, ui.p.muted(), false);
                launch.addView(new ProgressBar(this), new LinearLayout.LayoutParams(ui.dp(30), ui.dp(30)));
            } else {
                error(launch);
                ui.add(launch, action("Retry", PRIMARY, this::connect), 8);
            }
            ui.add(content, launch, 0);
            return;
        }
        switch (page) {
            case WALLETS -> walletsPage();
            case SETTINGS -> settingsPage();
            case NETWORK -> networkPage();
            case INBOX -> inboxPage();
            case SETUP -> setupPage();
            case SCAN -> {
                if (scanMode == ScanSurface.Mode.NODE || unlocked()) scanPage();
                else lockedPage();
            }
            default -> {
                if (!wallet.optBoolean("hasWallet")) firstRun();
                else if (!unlocked()) lockedPage();
                else switch (page) {
                    case ACTIVITY -> activity(false);
                    case DETAILS -> transaction();
                    case SEND -> sendPage();
                    case RECEIVE -> receivePage();
                    default -> overview();
                }
            }
        }
    }

    private LinearLayout header() {
        LinearLayout bar = ui.row();
        bar.setPadding(ui.dp(14), ui.dp(6), ui.dp(8), ui.dp(6));
        bar.setBackgroundColor(ui.p.raised());
        LinearLayout identity = ui.stack();
        TextView brand = ui.text("CAIRN", 19, ui.p.accent(), true);
        identity.addView(brand);
        TextView walletName = ui.text(wallet.optString("name", "Wallet workspace"), 13, ui.p.muted(), false);
        walletName.setMaxLines(1);
        walletName.setEllipsize(android.text.TextUtils.TruncateAt.END);
        identity.addView(walletName);
        identity.setContentDescription("Choose wallet");
        identity.setFocusable(true);
        identity.setOnClickListener(view -> walletPicker());
        bar.addView(identity, new LinearLayout.LayoutParams(0, -2, 1));
        bar.addView(action(networkTitle(), QUIET, this::networkPicker));
        bar.addView(action("Notices", QUIET, () -> navigate(Page.INBOX)));
        return bar;
    }

    private LinearLayout tabs() {
        LinearLayout row = ui.row();
        row.setBackgroundColor(ui.p.raised());
        row.setPadding(ui.dp(5), ui.dp(4), ui.dp(5), ui.dp(4));
        String[] names = {"Home", "Activity", "Wallets", "Settings"};
        Page[] levels = {Page.HOME, Page.ACTIVITY, Page.WALLETS, Page.SETTINGS};
        for (int i = 0; i < names.length; i++) {
            Page destination = levels[i];
            boolean selected = destination == page || (destination == Page.HOME && (page == Page.SEND || page == Page.RECEIVE || page == Page.SCAN));
            Button tab = action(names[i], QUIET, () -> navigate(destination));
            if (selected) tab.setBackground(ui.base(ui.p.selected(), ui.p.line(), 9));
            tab.setSelected(selected);
            tab.setPadding(0, ui.dp(6), 0, ui.dp(6));
            tab.setMaxLines(1);
            tab.setAutoSizeTextTypeUniformWithConfiguration(10, 14, 1, android.util.TypedValue.COMPLEX_UNIT_SP);
            row.addView(tab, new LinearLayout.LayoutParams(0, ui.dp(52), 1));
        }
        return row;
    }

    private void walletPicker() {
        if (!loaded || busy) return;
        JSONArray rows = array(wallet,"wallets");
        String[] labels = new String[rows.length()+1];
        for (int i=0; i<rows.length(); i++) {
            JSONObject row = rows.optJSONObject(i);
            labels[i] = (row.optBoolean("active") ? "✓  " : "") + row.optString("name") + " · Encrypted";
        }
        labels[rows.length()] = "Manage wallets";
        new AlertDialog.Builder(this).setTitle("Choose wallet").setItems(labels, (dialog, choice) -> {
            if (choice == rows.length()) navigate(Page.WALLETS);
            else selectWallet(rows.optJSONObject(choice));
        }).show();
    }

    private void selectWallet(JSONObject row) {
        call("select-wallet", value -> {
            applyWallet(value); page=Page.HOME; motion=null; authenticated=null;
        }, "id", row.optString("id"));
    }

    private void networkPicker() {
        new AlertDialog.Builder(this).setTitle("Network")
                .setSingleChoiceItems(new String[]{"Regtest · Development","Testnet · Test coins","Mainnet · Production"},
                        Arrays.asList(NETWORKS).indexOf(network), (dialog, selected) -> {
                            dialog.dismiss(); switchNetwork(NETWORKS[selected]);
                        }).setNegativeButton("Cancel",null).show();
    }

    private void firstRun() {
        LinearLayout card = section("Set up your wallet");
        label(card, networkTitle(), 14, ui.p.muted(), false);
        ui.add(card, action("Create wallet", PRIMARY, () -> openSetup("create")), 8);
        label(card, "Create an encrypted wallet on this phone.", 14, ui.p.muted(), false);
        ui.add(card, action("Restore wallet", SECONDARY, () -> restoreFile.launch(new String[]{"*/*"})), 8);
        label(card, "Import an encrypted Cairn wallet backup.", 14, ui.p.muted(), false);
        ui.add(card, action("Node setup", QUIET, () -> navigate(Page.NETWORK)), 6);
        ui.add(content, card, 0);
    }

    private void openSetup(String type) { setup=type; page=Page.SETUP; failure=""; render(); }

    private void setupPage() {
        boolean restore = "restore".equals(setup);
        LinearLayout card = section(restore ? "Restore wallet" : "Create wallet");
        label(card, networkTitle(), 14, ui.p.muted(), false);
        EditText name = ui.input("Wallet name", "", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        ui.add(card, name, 8);
        label(card, restore ? "Use the password for the encrypted Cairn backup." : "Choose a password with at least eight bytes.",
                14, ui.p.muted(), false);
        password(card, restore ? "Verify backup" : "Create wallet", secret -> {
            if (busy) { Arrays.fill(secret,(byte)0); return; }
            String title=name.getText().toString().trim();
            if (!restore) protect("create-wallet", secret, value -> { applyWallet(value); page=Page.HOME; notify("Wallet created"); }, "name", title);
            else {
                Uri source = recovery;
                run(() -> {
                    try (InputStream input = getContentResolver().openInputStream(source)) {
                        if (input == null) throw new IllegalArgumentException("wallet-backup-format");
                        byte[] bytes = WalletFiles.readBackup(input);
                        if (bytes.length > 4096) throw new IllegalArgumentException("wallet-size");
                        String envelope = android.util.Base64.encodeToString(bytes, android.util.Base64.NO_WRAP);
                        return request("restore-wallet", secret, "name", title, "envelope", envelope);
                    } finally { Arrays.fill(secret,(byte)0); }
                }, value -> { applyWallet(value); page=Page.HOME; notify("Wallet restored"); });
            }
        });
        error(card);
        ui.add(content, card, 0);
    }

    private void lockedPage() {
        LinearLayout card = section(Boolean.TRUE.equals(motion) ? "Wallet unlocked" : "Wallet locked");
        VaultArtwork vault = new VaultArtwork(this, ui.p, Boolean.TRUE.equals(motion), motion != null);
        ui.add(card, vault, 10);
        vault.getLayoutParams().height = ui.dp(142);
        label(card, wallet.optString("name","Wallet") + " · " + networkTitle(), 15, ui.p.muted(), false);
        if (array(wallet,"wallets").length() > 1) ui.add(card, action("Switch wallet", QUIET, this::walletPicker), 5);
        if (busy || motion != null) ui.add(card, new ProgressBar(this), 7);
        else password(card, "Unlock", secret -> { setup="unlock"; protect("unlock", secret, this::unlockedReply); });
        error(card);
        ui.add(content, card, 0);
    }

    private void password(LinearLayout card, String submit, Consumer<byte[]> accept) {
        LinearLayout fieldRow = ui.row();
        EditText field = ui.input("Wallet password", "", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        field.setSingleLine();
        field.setImeOptions(EditorInfo.IME_ACTION_DONE);
        fieldRow.addView(field, new LinearLayout.LayoutParams(0, -2, 1));
        Button toggle = action("Show", QUIET, () -> { });
        toggle.setOnClickListener(view -> {
            revealing = !revealing;
            field.setTransformationMethod(revealing ? null : android.text.method.PasswordTransformationMethod.getInstance());
            field.setSelection(field.length());
            toggle.setText(revealing ? "Hide" : "Show");
        });
        fieldRow.addView(toggle);
        ui.add(card, fieldRow, 8);
        Runnable send = () -> {
            if (busy || field.length()==0) return;
            char[] entry = new char[field.length()];
            field.getText().getChars(0,field.length(),entry,0);
            field.getText().clear();
            var chars = CharBuffer.wrap(entry);
            var encoded = StandardCharsets.UTF_8.encode(chars);
            byte[] data = new byte[encoded.remaining()];
            encoded.get(data);
            Arrays.fill(entry,'\0');
            if (encoded.hasArray()) Arrays.fill(encoded.array(),(byte)0);
            revealing = false;
            accept.accept(data);
        };
        field.setOnEditorActionListener((view,id,event) -> {
            if (id != EditorInfo.IME_ACTION_DONE) return false;
            send.run(); return true;
        });
        ui.add(card, action(submit, PRIMARY, send), 8);
        if (!failure.isEmpty()) field.requestFocus();
    }

    private void overview() {
        LinearLayout card = section("Available to spend");
        JSONObject funds = report.optJSONObject("balance");
        number(card, funds, "spendable", 37);
        ui.add(card, action(masking ? "Show balances" : "Hide balances", QUIET, () -> {
            masking = !masking;
            getPreferences(MODE_PRIVATE).edit().putBoolean("mask",masking).apply();
            render();
        }), 4);
        label(card, fetched == 0 ? "Balance unavailable" : "Updated " + age(fetched), 14, ui.p.muted(), false);
        if (funds != null) {
            for (String[] item : new String[][]{{"Confirmed","confirmed"},{"Pending","unconfirmed"},{"Immature","immature"},{"Reserved","reserved"}}) {
                LinearLayout values = ui.row();
                values.addView(ui.text(item[0],14,ui.p.muted(),false),new LinearLayout.LayoutParams(0,-2,1));
                values.addView(ui.text(units(funds,item[1]),15,ui.p.ink(),true));
                ui.add(card,values,4);
            }
        }
        ui.add(content,card,0);
        ui.pair(content, action("Send CRN",PRIMARY,()->navigate(Page.SEND)), action("Receive",SECONDARY,()->navigate(Page.RECEIVE)),10);
        ui.pair(content, action("Scan payment code",SECONDARY,()->startScan(ScanSurface.Mode.PAYMENT)), action("Network",SECONDARY,()->navigate(Page.NETWORK)),8);
        if (wallet.isNull("endpoint") || "disconnected".equals(node.optString("state"))) {
            LinearLayout trouble=ui.card();
            label(trouble, wallet.isNull("endpoint") ? "No node selected" : "Connection lost", 17, ui.p.warning(), true);
            ui.add(trouble, action("Open network", SECONDARY, () -> navigate(Page.NETWORK)), 8);
            ui.add(content,trouble,10);
        }
        activity(true);
    }

    private void walletsPage() {
        heading("Wallets");
        ui.pair(content,action("Create",PRIMARY,()->openSetup("create")),action("Restore",SECONDARY,()->restoreFile.launch(new String[]{"*/*"})),8);
        JSONArray list=array(wallet,"wallets");
        for (int i=0;i<list.length();i++) {
            JSONObject row=list.optJSONObject(i);
            boolean active=row.optBoolean("active");
            LinearLayout card=section(row.optString("name"));
            label(card, active ? "Active · Encrypted" : "Encrypted",14,ui.p.muted(),false);
            ui.add(card,action(active ? "Open wallet" : "Switch to wallet", SECONDARY,
                    () -> { if(active) navigate(Page.HOME); else selectWallet(row); }),6);
            if(active){
                ui.add(card,action("Rename wallet",QUIET,()->rename(row,false)),4);
                if(unlocked()){
                    ui.add(card,action("Lock wallet",SECONDARY,()->lock(true)),5);
                    ui.add(card,action("Export encrypted backup",SECONDARY,()->confirmPassword("Export backup", secret ->
                        protect("backup",secret,value -> {
                            export=android.util.Base64.decode(value.optString("envelope"),android.util.Base64.DEFAULT);
                            backupFile.launch("cairn-backup.wallet");
                        }))),5);
                }
            }
            ui.add(card,action("Remove from list",DESTRUCTIVE,()->new AlertDialog.Builder(this)
                    .setTitle("Remove "+row.optString("name")+"?")
                    .setMessage("The encrypted file remains on this device. Keep a separate encrypted backup so you can restore it.")
                    .setPositiveButton("Continue",(d,w)->confirmPassword("Confirm removal",secret->
                        protect("remove-wallet",secret,this::applyWallet,"id",row.optString("id"))))
                    .setNegativeButton("Cancel",null).show()),6);
            ui.add(content,card,9);
        }
        error(content);
    }

    private void confirmPassword(String title, Consumer<byte[]> accept) {
        LinearLayout card=ui.stack();
        card.setPadding(ui.dp(18),ui.dp(10),ui.dp(18),ui.dp(12));
        password(card,title,secret -> { if(credentialDialog!=null) credentialDialog.dismiss(); accept.accept(secret); });
        credentialDialog=new AlertDialog.Builder(this).setTitle(title).setView(card).setNegativeButton("Cancel",null).show();
        credentialDialog.setOnDismissListener(dialog -> credentialDialog=null);
    }

    private void rename(JSONObject row, boolean nodeEntry) {
        EditText label=ui.input("Name",row.optString("name"),InputType.TYPE_CLASS_TEXT);
        new AlertDialog.Builder(this).setTitle(nodeEntry?"Rename node":"Rename wallet").setView(label)
                .setPositiveButton("Save",(d,w)->call(nodeEntry?"rename-node":"rename-wallet",
                        value->{wallet=value;notify("Name saved");},"id",row.optString("id"),"name",label.getText().toString()))
                .setNegativeButton("Cancel",null).show();
    }

    private void writeBackup(Uri path) {
        byte[] encrypted=export; export=null;
        if(path==null || encrypted==null) return;
        run(()->{
            try(var output=getContentResolver().openOutputStream(path,"w")){
                if(output==null) throw new IllegalStateException("workspace-response");
                output.write(encrypted);
            }
            return new JSONObject();
        },value->notify("Encrypted backup saved"));
    }

    private void networkPage() {
        heading("Network");
        LinearLayout state=section(networkTitle());
        String status=node.optString("state");
        label(state, switch(status){case "connected"->"● Connected";case "disconnected"->"! Connection lost";default->"○ Select or test a node";},
                16, "connected".equals(status)?ui.p.accent():ui.p.warning(),true);
        if(!node.isNull("lastContact")) label(state,"Last contact "+age(node.optLong("lastContact")),14,ui.p.muted(),false);
        JSONObject chain=node.optJSONObject("chain");
        if(chain!=null) label(state,"Node chain height "+chain.optLong("height"),14,ui.p.muted(),false);
        ui.add(state,action("Reconnect and test",SECONDARY,()->call("reconnect",value->node=value)),7);
        ui.add(content,state,0);
        JSONArray nodes=array(wallet,"nodes");
        for(int i=0;i<nodes.length();i++){
            JSONObject row=nodes.optJSONObject(i);
            LinearLayout card=section(row.optString("name"));
            label(card,row.optString("endpoint")+(row.optBoolean("active")?" · Selected":""),14,ui.p.muted(),false);
            ui.pair(card,action("Use this node",SECONDARY,()->call("use-node",this::applyWallet,"id",row.optString("id"))),
                action("Rename",QUIET,()->rename(row,true)),7);
            ui.add(card,action("Test connection",QUIET,()->call("test-node", result ->
                notify("Saved "+networkTitle()+" node verified"), "id",row.optString("id"))),5);
            ui.add(card,action("Remove node",DESTRUCTIVE,()->call("remove-node",this::applyWallet,"id",row.optString("id"))),5);
            ui.add(content, card,8);
        }
        LinearLayout pair=section("Pair a node");
        ui.add(pair,action("Scan node QR",PRIMARY,()->startScan(ScanSurface.Mode.NODE)),6);
        EditText title=edit(pair,"Node name",nodeName,InputType.TYPE_CLASS_TEXT, value->nodeName=value);
        edit(pair,"Paste pairing invitation",invitation,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE,value->invitation=value);
        ui.add(pair,action("Review invitation",SECONDARY,this::inspectInvitation),7);
        if(invitationInfo!=null && inspected.equals(invitation.trim())){
            label(pair,invitationInfo.optString("address"),16,ui.p.ink(),true);
            label(pair,invitationInfo.optString("network"),14,ui.p.muted(),false);
            identifier(pair,"Identity fingerprint",invitationInfo.optString("fingerprint"));
            ui.add(pair,action("Confirm pairing",PRIMARY,()->call("pair-node", value -> {
                applyWallet(value); invitation=""; inspected=""; invitationInfo=null;notify("Node paired");
            },"name",title.getText().toString(),"invitation",inspected)),7);
        }
        error(pair);
        ui.add(content,pair,9);
    }

    private void inspectInvitation() {
        String exact = invitation.trim();
        call("inspect-invitation", value -> { inspected=exact; invitationInfo=value; page=Page.NETWORK; },
                "invitation", exact);
    }

    private void startScan(ScanSurface.Mode mode) {
        scanMode=mode;
        cameraUnavailable=false;
        page=Page.SCAN;
        failure="";
        render();
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED){
            cameraPermission.launch(Manifest.permission.CAMERA);
        }
    }

    private void scanPage() {
        heading(scanMode==ScanSurface.Mode.NODE?"Scan node invitation":"Scan payment address");
        LinearLayout card=ui.card();
        if(!cameraUnavailable && checkSelfPermission(Manifest.permission.CAMERA)==PackageManager.PERMISSION_GRANTED){
            ScanSurface scanner=new ScanSurface(this,this,ui,scanMode,this::handleScan,problem->{cameraUnavailable=true;failure=problem;render();});
            card.addView(scanner,new LinearLayout.LayoutParams(-1,ui.dp(265)));
        } else label(card,"Enable the camera in app permissions, or import a QR image.",15,ui.p.warning(),false);
        ui.add(card,action("Import QR image",SECONDARY,()->{
            pickingScanImage=true; imageFile.launch(new String[]{"image/*"});
        }),8);
        EditText decoded=ui.input("Paste a decoded value","",InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        ui.add(card,decoded,6);
        ui.add(card,action("Use decoded value",PRIMARY,()->handleScan(decoded.getText().toString())),7);
        ui.add(card,action("Close scan",QUIET,()->navigate(scanMode==ScanSurface.Mode.NODE?Page.NETWORK:Page.SEND)),4);
        error(card);
        ui.add(content,card,0);
    }

    private void handleScan(String value) {
        if(page!=Page.SCAN || busy || value.isBlank()) return;
        if(scanMode==ScanSurface.Mode.NODE){
            invitation=value.trim();inspectInvitation();
        } else {
            call("validate-address", response -> {
                recipient=response.optString("address"); review=null; result=null;page=Page.SEND;
            },"address",value.trim());
        }
    }

    private void sendPage() {
        heading("Send CRN");
        LinearLayout form=ui.card();
        label(form,wallet.optString("name")+" · "+networkTitle(),14,ui.p.muted(),false);
        if (result == null && !wallet.isNull("uncertain")) {
            try { result = new JSONObject().put("txid", wallet.getString("uncertain")).put("uncertain", true); }
            catch (org.json.JSONException ignored) { result = null; }
        }
        if(result!=null){
            label(form,result.optBoolean("uncertain")?"Outcome unknown":"Payment submitted",22,ui.p.ink(),true);
            identifier(form,"Transaction ID",result.optString("txid"));
            String id=result.optString("txid");
            ui.add(form,action("Check status",PRIMARY,()->call("payment-status",value->{
                String status=value.optString("state");
                notify(switch(status){case "mempool"->"Awaiting confirmation";case "confirmed","confirmed-pruned"->"Payment confirmed";default->"Node has no record of this payment";});
                if("mempool".equals(status) || status.startsWith("confirmed")) {
                    try { result.put("uncertain",false); wallet.remove("uncertain"); }
                    catch (org.json.JSONException ignored) { }
                }
            },"txid",id)),7);
            if(result.optBoolean("uncertain")) ui.add(form,action("Retry same transaction",SECONDARY,()->call("rebroadcast", value->{
                if(id.equals(value.optString("txid"))) {
                    try { result.put("uncertain",false); wallet.remove("uncertain"); }
                    catch (org.json.JSONException ignored) { }
                    notify("Payment submitted");
                }
            },"txid",id)),5);
            if(!result.optBoolean("uncertain")) ui.add(form,action("New payment",QUIET,()->{result=null;recipient="";amount="";render();}),5);
        } else if(review!=null){
            label(form,"Review payment",22,ui.p.ink(),true);
            for(String[] item:new String[][]{{"Amount","amount"},{"Network fee","fee"},{"Total debit","total"}}){
                label(form,item[0]+"  "+units(review,item[1]),16,ui.p.ink(),true);
            }
            identifier(form,"Recipient",review.optString("address"));
            password(form,"Authorize and send",secret->protect("send",secret,value->{result=value;review=null;},"approval",review.optString("approval")));
            ui.add(form,action("Edit payment",SECONDARY,()->call("cancel",ignored->review=null)),6);
        } else {
            label(form,"Available "+units(report.optJSONObject("balance"),"spendable"),14,ui.p.muted(),false);
            edit(form,"Recipient address",recipient,InputType.TYPE_CLASS_TEXT,value->recipient=value);
            ui.add(form,action("Scan address",SECONDARY,()->startScan(ScanSurface.Mode.PAYMENT)),6);
            edit(form,"Amount in CRN",amount,InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL,value->amount=value);
            if(wallet.isNull("endpoint")) {
                label(form,"Connect a node to review the network fee and submit payments.",15,ui.p.warning(),false);
                ui.add(form,action("Open network",SECONDARY,()->navigate(Page.NETWORK)),6);
            } else ui.add(form,action("Review payment",PRIMARY,()->call("prepare",value->{
                if(value.has("funding")) failure=value.optJSONObject("funding").has("singlePayment")
                        && !value.optJSONObject("funding").isNull("singlePayment")
                        ?"This payment needs too many inputs. Review a smaller amount.":"Available outputs do not cover the amount and fee.";
                else review=value;
            },"address",recipient.trim(),"amount",amount.trim())),8);
        }
        error(form);
        ui.add(content,form,0);
    }

    private void receivePage() {
        heading("Receive CRN");
        LinearLayout card=ui.card();
        label(card,wallet.optString("name")+" · "+networkTitle(),14,ui.p.muted(),false);
        String address=wallet.optString("address");
        try {
            var grid=new QRCodeWriter().encode(address,BarcodeFormat.QR_CODE,384,384);
            int size=grid.getWidth();
            int[] pixels=new int[size*size];
            for(int y=0;y<size;y++) for(int x=0;x<size;x++) pixels[y*size+x]=grid.get(x,y)?Color.BLACK:Color.WHITE;
            ImageView code=new ImageView(this);
            code.setImageBitmap(Bitmap.createBitmap(pixels,size,size,Bitmap.Config.ARGB_8888));
            code.setScaleType(ImageView.ScaleType.FIT_CENTER);
            code.setContentDescription("Receiving address QR code");
            LinearLayout.LayoutParams slot=new LinearLayout.LayoutParams(-1,ui.dp(210));
            slot.topMargin=ui.dp(9);card.addView(code,slot);
        } catch(Exception invalid){label(card,"The QR could not be rendered. Copy the address below.",14,ui.p.warning(),false);}
        identifier(card,"Receiving address",address);
        ui.pair(card,action("Copy address",PRIMARY,()->copy(address,"Receiving address copied")),action("Share",SECONDARY,()->{
            Intent share=new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT,address);
            startActivity(Intent.createChooser(share,"Share receiving address"));
        }),8);
        ui.add(content,card,0);
    }

    private void activity(boolean recent) {
        heading(recent?"Recent activity":"Activity");
        if(!recent){
            LinearLayout filters=ui.row();
            String[] choices={"All","Sent","Received"};
            for(int i=0;i<choices.length;i++){
                int selected=i;
                Button choice=action(choices[i],selected==filter?PRIMARY:SECONDARY,()->{filter=selected;render();});
                filters.addView(choice,new LinearLayout.LayoutParams(0,-2,1));
            }
            ui.add(content,filters,5);
            EditText term=ui.input("Search transaction ID",search,InputType.TYPE_CLASS_TEXT);
            term.setImeOptions(EditorInfo.IME_ACTION_SEARCH);
            term.setOnEditorActionListener((view,id,event)->{search=term.getText().toString();render();return true;});
            ui.pair(content,term,action("Find",SECONDARY,()->{search=term.getText().toString();render();}),5);
        }
        JSONArray rows=array(history,"entries");
        int displayed=0;
        for(int i=0;i<rows.length();i++){
            JSONObject row=rows.optJSONObject(i);
            String net=row.optString("net");
            if(!recent&&((filter!=0&&(filter==1)!=net.startsWith("-"))||!row.optString("txid").contains(search.trim().toLowerCase(java.util.Locale.ROOT)))) continue;
            if(recent&&displayed==4)break;
            displayed++;
            LinearLayout item=ui.card();
            LinearLayout lead=ui.row();
            lead.addView(ui.text(direction(row),16,ui.p.ink(),true),new LinearLayout.LayoutParams(0,-2,1));
            lead.addView(ui.text(units(row,"net"),16,ui.p.ink(),true));
            item.addView(lead);
            label(item,activityDate(row)+" · "+status(row),14,ui.p.muted(),false);
            item.setOnClickListener(view->{details=row;page=Page.DETAILS;render();});
            item.setFocusable(true);
            ui.add(content,item,6);
        }
        if(displayed==0) label(content,fetched==0?"Activity has not loaded.":"No matching activity.",15,ui.p.muted(),false);
        if(recent) ui.add(content,action("View activity",QUIET,()->navigate(Page.ACTIVITY)),6);
        else if(!history.isNull("cursor")) ui.add(content,action("Older transactions",SECONDARY,()->call("history",value->history=value,
                "cursor",history.opt("cursor"),"tip",history.opt("tip"))),7);
    }

    private void transaction() {
        heading("Transaction");
        if(details==null)return;
        LinearLayout card=section(direction(details));
        number(card,details,"net",32);
        label(card,status(details)+" · "+networkTitle()+" · "+activityDate(details),14,ui.p.muted(),false);
        String txid=details.optString("txid");
        identifier(card,"Transaction ID",txid);
        ui.pair(card,action("Copy ID",PRIMARY,()->copy(txid,"Transaction ID copied")),
                action("Back to activity",SECONDARY,()->navigate(Page.ACTIVITY)),8);
        ui.add(content,card,0);
    }

    private void settingsPage() {
        heading("Settings");
        LinearLayout display=section("Appearance");
        String[] values={"system","light","dark"};
        ui.add(display,action("System, Light or Dark",SECONDARY,()->new AlertDialog.Builder(this).setTitle("Appearance")
                .setSingleChoiceItems(new String[]{"System","Light","Dark"},Arrays.asList(values).indexOf(getPreferences(MODE_PRIVATE).getString("appearance","system")),
                        (dialog,index)->{dialog.dismiss();getPreferences(MODE_PRIVATE).edit().putString("appearance",values[index]).apply();
                            getDelegate().setLocalNightMode(mode(values[index]));})
                .setNegativeButton("Cancel",null).show()),6);
        ui.add(display,action("Open network",SECONDARY,()->navigate(Page.NETWORK)),6);
        ui.add(display,action("Wallet security",SECONDARY,()->navigate(Page.WALLETS)),6);
        ui.add(content,display,0);
    }

    private void inboxPage() {
        heading("Notifications");
        JSONArray rows=array(inbox,"entries");
        if(rows.length()==0) label(content,"No wallet events in this session.",15,ui.p.muted(),false);
        else ui.add(content,action("Mark all as read",QUIET,()->call("read-notifications",value->inbox=value)),5);
        for(int i=0;i<rows.length();i++){
            JSONObject event=rows.optJSONObject(i);
            LinearLayout row=section((event.optBoolean("read")?"":"● ")+event.optString("title"));
            label(row, age(event.optLong("time")),14,ui.p.muted(),false);
            ui.add(content,row,6);
        }
    }

    private void copy(String value,String message){
        getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Cairn",value));
        notify(message);
    }

    private void notify(String message){
        notice=message;
        main.postDelayed(()->{if(notice.equals(message)){notice="";if(running && !closed)render();}},4000);
        if(running) render();
    }

    private Button action(String text,Surface.Role role,Runnable click){
        return ui.action(text,role,()->{if(!busy)click.run();});
    }

    private TextView label(LinearLayout parent,String text,int size,int color,boolean bold){
        TextView line=ui.text(text,size,color,bold);ui.add(parent,line,3);return line;
    }

    private LinearLayout section(String title) {
        LinearLayout card=ui.card();label(card,title,20,ui.p.ink(),true);return card;
    }

    private void heading(String title) { label(content,title,29,ui.p.ink(),true).setAccessibilityHeading(true); }

    private void error(LinearLayout parent){
        if(!failure.isEmpty()) label(parent,failure,14,ui.p.error(),true)
                .setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    }

    private void number(LinearLayout parent,JSONObject body,String key,int size){
        TextView value=label(parent,units(body,key),size,ui.p.ink(),true);
        value.setTypeface(Typeface.MONOSPACE,Typeface.BOLD);
        value.setMaxLines(1);
        value.setHeight(ui.dp(size+17));
        value.setAutoSizeTextTypeUniformWithConfiguration(16,size,1,android.util.TypedValue.COMPLEX_UNIT_SP);
    }

    private void identifier(LinearLayout parent,String caption,String text){
        label(parent,caption,13,ui.p.muted(),true);
        TextView value=label(parent,text,14,ui.p.ink(),false);
        value.setTypeface(Typeface.MONOSPACE);value.setTextIsSelectable(true);
    }

    private EditText edit(LinearLayout parent,String caption,String value,int type,Consumer<String> update){
        label(parent,caption,14,ui.p.ink(),true);
        EditText field=ui.input(caption,value,type);
        field.addTextChangedListener(new TextWatcher(){
            public void beforeTextChanged(CharSequence text,int start,int count,int after){}
            public void onTextChanged(CharSequence text,int start,int before,int count){ update.accept(text.toString()); }
            public void afterTextChanged(Editable text){}
        });
        ui.add(parent,field,5);return field;
    }

    private String units(JSONObject value,String key){
        if(masking)return "•••••• CRN";
        String grains=value==null?"":value.optString(key);
        if(!grains.matches("-?[0-9]{1,17}"))return "—";
        return new java.math.BigDecimal(grains).movePointLeft(8).stripTrailingZeros().toPlainString()+"\u00a0CRN";
    }

    private static JSONArray array(JSONObject root,String key){
        JSONArray value=root.optJSONArray(key);return value==null?new JSONArray():value;
    }

    private String networkTitle(){return switch(network){case "mainnet"->"Mainnet";case "testnet"->"Testnet";default->"Regtest";};}

    private static String age(long at){
        long seconds=Math.max(0,Instant.now().getEpochSecond()-at);
        return seconds<60?seconds+" sec ago":DateTimeFormatter.ofPattern("d MMM, HH:mm").withZone(ZoneId.systemDefault()).format(Instant.ofEpochSecond(at));
    }

    private static String direction(JSONObject row){
        return row.optBoolean("coinbase")?"Mining reward":row.optString("net").startsWith("-")?"Sent":"Received";
    }

    private static String status(JSONObject row){
        int confirmations=row.optInt("confirmations");
        return confirmations>0?confirmations+" confirmations":"Awaiting confirmation";
    }

    private static String activityDate(JSONObject row) {
        if (row.isNull("time")) return "Block "+row.optLong("height");
        return java.time.format.DateTimeFormatter.ISO_LOCAL_DATE.withZone(java.time.ZoneOffset.UTC)
                .format(java.time.Instant.ofEpochSecond(row.optLong("time")));
    }

    private static String errorText(String key){
        if(key==null) return "Cairn could not complete the operation.";
        return switch(key){
            case "wallet-authentication-failed"->"That password did not unlock this wallet.";
            case "wallet-format-network-kdf","phone-invitation-network","address-network"->"Select the network that matches this wallet, invitation or address.";
            case "phone-invitation-expired-or-clock"->"The invitation expired. Generate a fresh invitation at the node.";
            case "phone-connect"->"Could not reach this node. Check its endpoint and try again.";
            case "payment-review-expired","payment-review-changed"->"Review this payment again before signing.";
            case "wallet-size","wallet-backup-format"->"Choose an encrypted Cairn wallet backup.";
            case "wallet-file-missing"->"The selected wallet file could not be found.";
            case "name-length-or-character"->"Enter a name from 1 to 48 characters.";
            case "check-previous-payment"->"Check the earlier payment status before preparing another payment.";
            case "qr-image","qr-image-size","qr-image-no-code"->"The image must contain a readable QR code.";
            case "workspace-unavailable"->"Wallet storage could not be opened.";
            default->"Cairn could not finish the operation. Check the wallet, network and node settings.";
        };
    }
}
