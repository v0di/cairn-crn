package org.cairn.wallet;

import android.app.Activity;
import android.app.Instrumentation;
import android.os.Bundle;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.SecureRandom;
import java.util.Arrays;
import java.util.Comparator;
import java.util.stream.Collectors;
import org.json.JSONObject;

public final class WalletStorageInstrumentation extends Instrumentation {
    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        start();
    }

    @Override public void onStart() {
        var results = new Bundle();
        int status = Activity.RESULT_CANCELED;
        String phase = "create isolated workspace";
        byte[] password = new byte[32];
        new SecureRandom().nextBytes(password);
        try {
            Path root = Files.createTempDirectory(getTargetContext().getNoBackupFilesDir().toPath(),
                    "cairn-wallet-storage-test-");
            try {
                for (String network : new String[]{"mainnet", "testnet", "regtest"}) {
                    phase = network + " create, reopen, back up, restore and unlock";
                    checkWallet(root, network, password);
                }
                phase = "clean isolated workspace";
            } finally {
                removeFixture(root);
            }
            results.putString("wallet_storage", "PASS on Mainnet, Testnet and Regtest");
            status = Activity.RESULT_OK;
        } catch (Exception failure) {
            String reason = failure.getMessage();
            if (reason == null || !reason.matches("[a-z0-9-]{1,72}")) {
                reason = failure.getClass().getSimpleName();
            }
            results.putString("wallet_storage", "FAIL " + phase + " (" + reason + ")");
        } finally {
            Arrays.fill(password, (byte) 0);
        }
        finish(status, results);
    }

    private static void checkWallet(Path root, String network, byte[] password) throws Exception {
        String origin = root.resolve("origin").toString();
        try (var bridge = new RustBridge(origin, network)) {
            var created = request(bridge, new JSONObject().put("op", "create-wallet")
                    .put("name", "Disposable Android test"), password);
            verify(created.optBoolean("hasWallet") && created.optBoolean("locked"), "wallet-created-locked");
        }

        String address;
        String envelope;
        try (var bridge = new RustBridge(origin, network)) {
            var unlock = new JSONObject().put("op", "unlock");
            address = request(bridge, unlock, password).getString("address");
            verify(!address.isEmpty(), "wallet-address");
            envelope = request(bridge, new JSONObject().put("op", "backup"), password).getString("envelope");
        }

        try (var bridge = new RustBridge(root.resolve("restore").toString(), network)) {
            var restore = new JSONObject().put("op", "restore-wallet").put("name", "Restored Android test")
                    .put("envelope", envelope);
            verify(request(bridge, restore, password).optBoolean("hasWallet"), "wallet-restored");
            var unlock = new JSONObject().put("op", "unlock");
            verify(address.equals(request(bridge, unlock, password).getString("address")), "restored-address");
        }
    }

    private static JSONObject request(RustBridge bridge, JSONObject command, byte[] password) throws Exception {
        return bridge.request(command, password.clone());
    }

    private static void verify(boolean condition, String reason) {
        if (!condition) throw new IllegalStateException(reason);
    }

    private static void removeFixture(Path root) throws IOException {
        try (var paths = Files.walk(root)) {
            for (Path path : paths.sorted(Comparator.reverseOrder()).collect(Collectors.toList())) {
                Files.delete(path);
            }
        }
    }
}
