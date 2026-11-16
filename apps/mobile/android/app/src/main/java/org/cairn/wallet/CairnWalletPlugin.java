package org.cairn.wallet;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import android.util.Base64;
import android.view.WindowManager;
import androidx.activity.result.ActivityResult;
import com.getcapacitor.JSObject;
import com.getcapacitor.PermissionState;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.ActivityCallback;
import com.getcapacitor.annotation.CapacitorPlugin;
import com.getcapacitor.annotation.Permission;
import com.getcapacitor.annotation.PermissionCallback;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.util.Arrays;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;
import org.json.JSONObject;

@CapacitorPlugin(
    name = "CairnWallet",
    permissions = {
      @Permission(
          alias = "camera",
          strings = {"android.permission.CAMERA"})
    })
public class CairnWalletPlugin extends Plugin {
  private static final String KEY = "cairn-native-session-v1";
  private final ThreadPoolExecutor jobs =
      new ThreadPoolExecutor(2, 2, 30, TimeUnit.SECONDS, new ArrayBlockingQueue<>(8));
  private String pendingExport;
  private volatile boolean pickerOpen;
  private volatile boolean cameraOpen;

  @PluginMethod
  public void scanQR(PluginCall call) {
    synchronized (this) {
      if (cameraOpen || pickerOpen) {
        call.reject("A camera or document picker is already open");
        return;
      }
      cameraOpen = true;
    }
    try {
      if (getPermissionState("camera") == PermissionState.GRANTED) openCamera(call);
      else requestPermissionForAlias("camera", call, "cameraPermission");
    } catch (Exception unavailable) {
      cameraOpen = false;
      call.reject("Camera unavailable. Enter the details manually.");
    }
  }

  @PermissionCallback
  private void cameraPermission(PluginCall call) {
    if (getPermissionState("camera") == PermissionState.GRANTED) openCamera(call);
    else {
      cameraOpen = false;
      call.reject("Camera permission denied. Enter the details manually.");
    }
  }

  private void openCamera(PluginCall call) {
    try {
      String purpose = "pairing".equals(call.getString("purpose")) ? "pairing" : "address";
      startActivityForResult(
          call,
          new Intent(getContext(), QRScanActivity.class).putExtra("purpose", purpose),
          "cameraResult");
    } catch (Exception error) {
      cameraOpen = false;
      call.reject("Camera unavailable. Enter the details manually.");
    }
  }

  @ActivityCallback
  private void cameraResult(PluginCall call, ActivityResult result) {
    cameraOpen = false;
    if (call == null) return;
    Intent data = result.getData();
    if (data != null && data.hasExtra("error")) {
      call.reject(data.getStringExtra("error"));
      return;
    }
    String value = data == null ? null : data.getStringExtra("value");
    if (result.getResultCode() != Activity.RESULT_OK || value == null) {
      call.resolve(new JSObject().put("cancelled", true));
      return;
    }
    if (value.length() > 1024) {
      call.reject("QR data is too large");
      return;
    }
    call.resolve(new JSObject().put("ScanResult", value).put("format", 0));
  }

  private AtomicFile sessionFile() {
    return new AtomicFile(new File(getContext().getNoBackupFilesDir(), "node-session-v1.bin"));
  }

  private SecretKey sessionKey() throws Exception {
    KeyStore store = KeyStore.getInstance("AndroidKeyStore");
    store.load(null);
    if (store.containsAlias(KEY)) return (SecretKey) store.getKey(KEY, null);
    KeyGenerator generator =
        KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
    generator.init(
        new KeyGenParameterSpec.Builder(
                KEY, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUnlockedDeviceRequired(true)
            .build());
    return generator.generateKey();
  }

  private synchronized JSONObject readSession() throws Exception {
    if (!sessionFile().getBaseFile().exists()) return null;
    byte[] stored;
    try (InputStream input = sessionFile().openRead()) {
      stored = readBounded(input, 8192);
    }
    JSONObject encrypted = new JSONObject(new String(stored, StandardCharsets.UTF_8));
    Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
    cipher.init(
        Cipher.DECRYPT_MODE,
        sessionKey(),
        new GCMParameterSpec(128, Base64.decode(encrypted.getString("iv"), Base64.NO_WRAP)));
    cipher.updateAAD(KEY.getBytes(StandardCharsets.UTF_8));
    byte[] plain = cipher.doFinal(Base64.decode(encrypted.getString("data"), Base64.NO_WRAP));
    try {
      JSONObject result = new JSONObject(new String(plain, StandardCharsets.UTF_8));
      EndpointPolicy.normalize(result.getString("endpoint"));
      if (!result.getString("token").matches("[0-9a-f]{64}"))
        throw new IllegalStateException("Invalid session");
      return result;
    } finally {
      Arrays.fill(plain, (byte) 0);
    }
  }

  private synchronized void saveSession(String endpoint, String token) throws Exception {
    if (!token.matches("[0-9a-f]{64}"))
      throw new IllegalArgumentException("Invalid gateway session");
    Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
    cipher.init(Cipher.ENCRYPT_MODE, sessionKey());
    cipher.updateAAD(KEY.getBytes(StandardCharsets.UTF_8));
    byte[] plain =
        new JSONObject()
            .put("endpoint", endpoint)
            .put("token", token)
            .toString()
            .getBytes(StandardCharsets.UTF_8);
    try {
      JSONObject encrypted =
          new JSONObject()
              .put("iv", Base64.encodeToString(cipher.getIV(), Base64.NO_WRAP))
              .put("data", Base64.encodeToString(cipher.doFinal(plain), Base64.NO_WRAP));
      FileOutputStream output = null;
      try {
        output = sessionFile().startWrite();
        output.write(encrypted.toString().getBytes(StandardCharsets.UTF_8));
        sessionFile().finishWrite(output);
      } catch (Exception error) {
        sessionFile().failWrite(output);
        throw error;
      }
    } finally {
      Arrays.fill(plain, (byte) 0);
    }
  }

  private byte[] readBounded(InputStream input, int limit) throws Exception {
    if (input == null) throw new IllegalArgumentException("Empty gateway response");
    ByteArrayOutputStream output = new ByteArrayOutputStream();
    byte[] buffer = new byte[4096];
    int count;
    while ((count = input.read(buffer)) != -1) {
      if (output.size() + count > limit)
        throw new IllegalArgumentException("Data exceeds wallet size limit");
      output.write(buffer, 0, count);
    }
    return output.toByteArray();
  }

  private JSONObject request(String endpoint, String path, JSONObject data, String token)
      throws Exception {
    String safe = EndpointPolicy.normalize(endpoint);
    HttpURLConnection connection = (HttpURLConnection) new URL(safe + path).openConnection();
    connection.setConnectTimeout(10000);
    connection.setReadTimeout(10000);
    connection.setInstanceFollowRedirects(false);
    connection.setRequestProperty("Accept", "application/json");
    if (token != null) connection.setRequestProperty("Authorization", "Bearer " + token);
    try {
      if (data != null) {
        byte[] body = data.toString().getBytes(StandardCharsets.UTF_8);
        if (body.length > 70000) throw new IllegalArgumentException("Wallet request too large");
        connection.setRequestMethod("POST");
        connection.setRequestProperty("Content-Type", "application/json");
        connection.setDoOutput(true);
        connection.setFixedLengthStreamingMode(body.length);
        try (var output = connection.getOutputStream()) {
          output.write(body);
        }
      }
      int status = connection.getResponseCode();
      if (status >= 300 && status < 400)
        throw new IllegalArgumentException("Gateway redirects are not allowed");
      if (connection.getContentLengthLong() > 2100000)
        throw new IllegalArgumentException("Gateway response too large");
      JSONObject result;
      try (InputStream input =
          status >= 400 ? connection.getErrorStream() : connection.getInputStream()) {
        result = new JSONObject(new String(readBounded(input, 2100000), StandardCharsets.UTF_8));
      }
      if (status < 200 || status >= 300 || result.has("error"))
        throw new IllegalArgumentException(result.optString("error", "Gateway request failed"));
      return result;
    } finally {
      connection.disconnect();
    }
  }

  private void async(PluginCall call, Job job) {
    try {
      jobs.execute(() -> {
        try {
          job.run();
        } catch (Exception error) {
          call.reject(
              error instanceof IllegalArgumentException
                  ? error.getMessage()
                  : "Secure node operation failed. Check your connection, certificate and"
                      + " pairing.");
        }
      });
    } catch (Exception error) {
      call.reject("Wallet is busy; try again shortly");
    }
  }

  private interface Job {
    void run() throws Exception;
  }

  @PluginMethod
  public void info(PluginCall call) {
    async(
        call,
        () -> {
          JSONObject session = readSession();
          if (session == null) {
            call.resolve(new JSObject().put("authenticated", false));
            return;
          }
          JSONObject result =
              request(
                  session.getString("endpoint"), "/api/session", null, session.getString("token"));
          result.put("endpoint", session.getString("endpoint"));
          call.resolve(JSObject.fromJSONObject(result));
        });
  }

  @PluginMethod
  public void connect(PluginCall call) {
    async(
        call,
        () -> {
          String endpoint = EndpointPolicy.normalize(call.getString("endpoint")),
              code = call.getString("code");
          if (code == null || !code.matches("[0-9a-f]{32}"))
            throw new IllegalArgumentException("Enter the 32-character pairing code");
          JSONObject result =
              request(endpoint, "/api/native/connect", new JSONObject().put("code", code), null);
          saveSession(endpoint, result.getString("token"));
          call.resolve(
              new JSObject()
                  .put("authenticated", true)
                  .put("network", result.getString("network")));
        });
  }

  @PluginMethod
  public void rpc(PluginCall call) {
    async(
        call,
        () -> {
          String method = call.getString("method");
          if (!EndpointPolicy.METHODS.contains(method))
            throw new IllegalArgumentException("Unsupported wallet request");
          JSONObject session = readSession();
          if (session == null)
            throw new IllegalArgumentException("Connect your own HTTPS node gateway first");
          JSONObject result =
              request(
                  session.getString("endpoint"),
                  "/api/rpc",
                  new JSONObject()
                      .put("method", method)
                      .put("params", call.getObject("params", new JSObject())),
                  session.getString("token"));
          call.resolve(JSObject.fromJSONObject(result.getJSONObject("result")));
        });
  }

  @PluginMethod
  public void disconnect(PluginCall call) {
    async(
        call,
        () -> {
          JSONObject session = null;
          try {
            session = readSession();
            if (session != null)
              request(
                  session.getString("endpoint"),
                  "/api/disconnect",
                  new JSONObject(),
                  session.getString("token"));
          } finally {
            sessionFile().delete();
          }
          call.resolve(new JSObject().put("disconnected", true));
        });
  }

  @PluginMethod
  public void secure(PluginCall call) {
    getActivity()
        .runOnUiThread(() -> {
          if (!BuildConfig.DEBUG || Boolean.TRUE.equals(call.getBoolean("unlocked", false)))
            getActivity().getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
          else getActivity().getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
          call.resolve();
        });
  }

  @PluginMethod
  public void copy(PluginCall call) {
    try {
      String value = call.getString("value");
      EndpointPolicy.publicText(value);
      ClipboardManager clipboard =
          (ClipboardManager) getContext().getSystemService(Context.CLIPBOARD_SERVICE);
      clipboard.setPrimaryClip(ClipData.newPlainText("Cairn public address", value));
      call.resolve();
    } catch (Exception error) {
      call.reject("Invalid public address or transaction ID");
    }
  }

  @PluginMethod
  public void share(PluginCall call) {
    try {
      String value = call.getString("value");
      EndpointPolicy.publicText(value);
      Intent intent =
          new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, value);
      getActivity()
          .runOnUiThread(() -> {
            getActivity().startActivity(Intent.createChooser(intent, "Share Cairn address"));
            call.resolve();
          });
    } catch (Exception error) {
      call.reject("Invalid public address");
    }
  }

  @PluginMethod
  public void exportBackup(PluginCall call) {
    synchronized (this) {
      if (pickerOpen || cameraOpen) {
        call.reject("A document picker is already open");
        return;
      }
      pickerOpen = true;
    }
    try {
      String data = call.getString("data");
      validateBackup(data);

      pendingExport = data;
      Intent intent =
          new Intent(Intent.ACTION_CREATE_DOCUMENT)
              .addCategory(Intent.CATEGORY_OPENABLE)
              .setType("application/json")
              .putExtra(Intent.EXTRA_TITLE, "Cairn.wallet");
      startActivityForResult(call, intent, "exportResult");
    } catch (Exception error) {
      pendingExport = null;
      pickerOpen = false;
      call.reject("Choose a valid encrypted Cairn backup");
    }
  }

  @ActivityCallback
  private void exportResult(PluginCall call, ActivityResult result) {
    String data = pendingExport;
    pendingExport = null;
    pickerOpen = false;
    if (call == null) return;
    if (result.getResultCode() != Activity.RESULT_OK
        || result.getData() == null
        || result.getData().getData() == null) {
      call.resolve(new JSObject().put("saved", false));
      return;
    }
    try {
      try (var output =
          getContext().getContentResolver().openOutputStream(result.getData().getData(), "wt")) {
        if (output == null || data == null) throw new IllegalStateException();
        output.write(data.getBytes(StandardCharsets.UTF_8));
      }
      call.resolve(new JSObject().put("saved", true));
    } catch (Exception error) {
      call.reject("Backup could not be saved. Your wallet remains on this device");
    }
  }

  @PluginMethod
  public void importBackup(PluginCall call) {
    synchronized (this) {
      if (pickerOpen || cameraOpen) {
        call.reject("A document picker is already open");
        return;
      }
      pickerOpen = true;
    }
    Intent intent =
        new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*");
    startActivityForResult(call, intent, "importResult");
  }

  @ActivityCallback
  private void importResult(PluginCall call, ActivityResult result) {
    pickerOpen = false;
    if (call == null) return;
    if (result.getResultCode() != Activity.RESULT_OK
        || result.getData() == null
        || result.getData().getData() == null) {
      call.resolve(new JSObject().put("cancelled", true));
      return;
    }
    try (InputStream input =
        getContext().getContentResolver().openInputStream(result.getData().getData())) {
      String data = new String(readBounded(input, 4096), StandardCharsets.UTF_8);
      validateBackup(data);
      call.resolve(new JSObject().put("data", data));
    } catch (Exception error) {
      call.reject("Choose an intact encrypted Cairn .wallet backup smaller than 4KB");
    }
  }

  private void validateBackup(String data) throws Exception {
    if (data == null || data.getBytes(StandardCharsets.UTF_8).length > 4096)
      throw new IllegalArgumentException();
    JSONObject value = new JSONObject(data);
    if (value.length() != 8
        || value.getInt("format") != 1
        || !value.getString("ciphertext").matches("[0-9a-f]{64}")
        || !value.getString("tag").matches("[0-9a-f]{32}")
        || !value.getString("pub").matches("[0-9a-f]{64}")
        || value.getInt("network") < 1
        || value.getInt("network") > 3
        || !value.getString("salt").matches("[0-9a-f]{32}")
        || !value.getString("nonce").matches("[0-9a-f]{24}")
        || value.getJSONObject("kdf").length() != 4
        || !"scrypt".equals(value.getJSONObject("kdf").getString("name"))
        || value.getJSONObject("kdf").getInt("N") != 32768
        || value.getJSONObject("kdf").getInt("r") != 8
        || value.getJSONObject("kdf").getInt("p") != 1
        || value.has("seed")
        || value.has("password")) throw new IllegalArgumentException();
  }

  @Override
  protected void handleOnDestroy() {
    jobs.shutdownNow();
    pendingExport = null;
  }
}
