package org.cairn.wallet;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.json.JSONObject;

final class RustBridge implements AutoCloseable {
    static { System.loadLibrary("cairn_mobile"); }
    private long session;

    RustBridge(String directory, String network) {
        session = nativeOpen(directory.getBytes(StandardCharsets.UTF_8), network.getBytes(StandardCharsets.US_ASCII));
        if (session == 0) throw new IllegalStateException("workspace-unavailable");
    }

    synchronized JSONObject request(JSONObject command, byte[] secret) throws Exception {
        byte[] request = command.toString().getBytes(StandardCharsets.UTF_8);
        try {
            if (secret.length > 1024) throw new IllegalArgumentException("wallet-password-size");
            if (session == 0 || request.length > 32 * 1024) throw new IllegalArgumentException("workspace-command");
            String response = nativeRequest(session, request, secret);
            if (response == null) throw new IllegalStateException("workspace-response");
            JSONObject object = new JSONObject(response);
            if (object.has("error")) throw new IllegalArgumentException(object.getString("error"));
            return object.getJSONObject("result");
        } finally {
            Arrays.fill(secret, (byte) 0);
            Arrays.fill(request, (byte) 0);
        }
    }

    @Override public synchronized void close() {
        if (session != 0) nativeClose(session);
        session = 0;
    }

    private static native long nativeOpen(byte[] directory, byte[] network);
    private static native String nativeRequest(long handle, byte[] request, byte[] secret);
    private static native void nativeClose(long handle);
}
