package org.cairn.wallet;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.json.JSONObject;

final class RustBridge implements AutoCloseable {
  static { System.loadLibrary("cairn_mobile"); }
  private long handle;

  RustBridge(String directory, String network) {
    handle = nativeOpen(directory.getBytes(StandardCharsets.UTF_8), network.getBytes(StandardCharsets.US_ASCII));
    if (handle == 0) throw new IllegalStateException("Wallet storage is unavailable.");
  }

  JSONObject call(JSONObject command, byte[] password) throws Exception {
    byte[] input = command.toString().getBytes(StandardCharsets.UTF_8);
    try {
      if (input.length > 8192 || password.length > 1024) throw new IllegalArgumentException("Input is too large.");
      JSONObject response = new JSONObject(nativeRequest(handle, input, password));
      if (response.has("error")) throw new IllegalArgumentException(response.getString("error"));
      return response.getJSONObject("result");
    } finally {
      Arrays.fill(input, (byte) 0);
      Arrays.fill(password, (byte) 0);
    }
  }

  @Override public void close() {
    if (handle != 0) nativeClose(handle);
    handle = 0;
  }

  private static native long nativeOpen(byte[] directory, byte[] network);
  private static native void nativeClose(long handle);
  private static native String nativeRequest(long handle, byte[] command, byte[] password);
}
