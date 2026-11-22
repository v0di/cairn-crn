package org.cairn.wallet;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.json.JSONObject;

/** Bounded JNI access to the shared Rust wallet workspace. */
public final class RustBridge implements AutoCloseable {
    static { System.loadLibrary("cairn_mobile"); }

    private long handle;

    public RustBridge(String privateRoot, String network) {
        handle = nativeOpen(privateRoot.getBytes(StandardCharsets.UTF_8),
                ("work:" + network).getBytes(StandardCharsets.US_ASCII));
        if (handle == 0) throw new IllegalStateException("workspace-unavailable");
    }

    public synchronized JSONObject call(JSONObject request, byte[] secret) throws Exception {
        try {
            byte[] payload = request.toString().getBytes(StandardCharsets.UTF_8);
            try {
                if (handle == 0 || payload.length > 8192 || secret.length > 1024) {
                    throw new IllegalArgumentException("workspace-command");
                }
                String raw = nativeRequest(handle, payload, secret);
                if (raw == null) throw new IllegalStateException("workspace-response");
                JSONObject reply = new JSONObject(raw);
                if (reply.has("error")) throw new IllegalArgumentException(reply.getString("error"));
                return reply.getJSONObject("result");
            } finally { Arrays.fill(payload, (byte) 0); }
        } finally { Arrays.fill(secret, (byte) 0); }
    }

    @Override public synchronized void close() {
        if (handle != 0) nativeClose(handle);
        handle = 0;
    }

    private static native long nativeOpen(byte[] path, byte[] network);
    private static native String nativeRequest(long handle, byte[] request, byte[] secret);
    private static native void nativeClose(long handle);
}
