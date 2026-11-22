package org.cairn.wallet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public final class NativeWalletTest {
  private static byte[] password() {
    return "Instrumentation fixture password".getBytes(StandardCharsets.UTF_8);
  }

  @Test public void nativeBridgeCreatesBacksUpAndRestoresIsolatedWallets() throws Exception {
    var context = InstrumentationRegistry.getInstrumentation().getTargetContext();
    String root = new File(context.getNoBackupFilesDir(), "test-" + UUID.randomUUID()).getAbsolutePath();
    try (RustBridge source = new RustBridge(root + "/a", "testnet");
         RustBridge recovered = new RustBridge(root + "/b", "testnet");
         RustBridge other = new RustBridge(root + "/b", "regtest")) {
      JSONObject initial = source.call(new JSONObject().put("op", "wallet"), new byte[0]);
      assertEquals("testnet", initial.getString("network"));
      String receiving = source.call(new JSONObject().put("op", "create"), password()).getString("address");
      String backup = source.call(new JSONObject().put("op", "backup"), new byte[0]).getString("envelope");
      assertThrows(IllegalArgumentException.class,
          () -> source.call(new JSONObject().put("op", "create"), password()));
      assertEquals(backup, source.call(new JSONObject().put("op", "backup"), new byte[0]).getString("envelope"));
      JSONObject restore = new JSONObject().put("op", "restore").put("envelope", backup);
      assertEquals(receiving, recovered.call(restore, password()).getString("address"));
      JSONObject locked = source.call(new JSONObject().put("op", "lock"), new byte[0]);
      assertTrue(locked.getBoolean("locked"));
      assertTrue(locked.isNull("address"));
      IllegalArgumentException rejected = assertThrows(IllegalArgumentException.class,
          () -> source.call(new JSONObject().put("op", "backup"), new byte[0]));
      assertEquals("wallet-locked", rejected.getMessage());
      assertThrows(IllegalArgumentException.class, () -> source.call(new JSONObject().put("op", "unlock"),
          "An invalid fixture password".getBytes(StandardCharsets.UTF_8)));
      String active = source.call(new JSONObject().put("op", "unlock"), password()).getString("address");
      assertEquals(receiving, active);
      IllegalArgumentException err = assertThrows(IllegalArgumentException.class,
          () -> other.call(restore, password()));
      assertEquals("wallet-format-network-kdf", err.getMessage());
      assertNotEquals(receiving, other.call(new JSONObject().put("op", "create"), password()).getString("address"));
    }
    try (RustBridge reopened = new RustBridge(root + "/a", "testnet")) {
      JSONObject state = reopened.call(new JSONObject().put("op", "wallet"), new byte[0]);
      assertTrue(state.getBoolean("hasWallet"));
      assertTrue(state.getBoolean("locked"));
      assertTrue(state.isNull("address"));
    }
  }
}
