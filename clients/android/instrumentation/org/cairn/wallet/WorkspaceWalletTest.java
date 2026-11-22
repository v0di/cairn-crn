package org.cairn.wallet;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

@RunWith(AndroidJUnit4.class)
public class WorkspaceWalletTest {
    private static JSONObject request(String operation) throws Exception {
        return new JSONObject().put("op", operation);
    }

    private static byte[] secret() { return "Isolated device test".getBytes(StandardCharsets.UTF_8); }

    @Test public void workspaceRestartsLockedAndRestoresItsEncryptedBackup() throws Exception {
        File cache = InstrumentationRegistry.getInstrumentation().getTargetContext().getCacheDir();
        String root = new File(cache, "workspace-test-" + UUID.randomUUID()).getAbsolutePath();
        String address;
        try (RustBridge bridge = new RustBridge(root, "regtest")) {
            assertFalse(bridge.call(request("workspace"), new byte[0]).getBoolean("hasWallet"));
            assertTrue(bridge.call(request("create-wallet").put("name", "Isolated"), secret()).getBoolean("locked"));
            address = bridge.call(request("unlock"), secret()).getString("address");
            String backup = bridge.call(request("backup"), secret()).getString("envelope");
            bridge.call(request("restore-wallet").put("name", "Recovery").put("envelope", backup), secret());
            assertEquals(address, bridge.call(request("unlock"), secret()).getString("address"));
        }
        try (RustBridge bridge = new RustBridge(root, "regtest")) {
            assertTrue(bridge.call(request("workspace"), new byte[0]).getBoolean("locked"));
            try {
                bridge.call(request("unlock"), new byte[] {1});
                fail("Too-short credential was accepted");
            } catch (IllegalArgumentException expected) {
                assertEquals("password-length-12-to-1024", expected.getMessage());
            }
            try {
                bridge.call(request("unlock"), "Incorrect device test password".getBytes(StandardCharsets.UTF_8));
                fail("Invalid credential was accepted");
            } catch (IllegalArgumentException expected) {
                assertEquals("wallet-authentication-failed", expected.getMessage());
            }
            assertEquals(address, bridge.call(request("unlock"), secret()).getString("address"));
            assertFalse(bridge.call(request("switch-network").put("network", "testnet"), new byte[0]).getBoolean("hasWallet"));
        }
    }
}
