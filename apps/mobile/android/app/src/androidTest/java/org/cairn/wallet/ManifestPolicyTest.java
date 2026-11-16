package org.cairn.wallet;

import static org.junit.Assert.*;

import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public class ManifestPolicyTest {
  @Test
  public void installedAppHasExpectedIdentityAndPrivacyPolicy() throws Exception {
    Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
    assertEquals("org.cairn.wallet", context.getPackageName());
    int flags = context.getApplicationInfo().flags;
    assertEquals(0, flags & ApplicationInfo.FLAG_ALLOW_BACKUP);
    assertEquals(0, flags & ApplicationInfo.FLAG_USES_CLEARTEXT_TRAFFIC);
    String[] permissions =
        context
            .getPackageManager()
            .getPackageInfo(context.getPackageName(), PackageManager.GET_PERMISSIONS)
            .requestedPermissions;
    Set<String> actual = new HashSet<>(Arrays.asList(permissions));
    assertTrue(actual.remove("android.permission.INTERNET"));
    assertTrue(actual.remove("android.permission.CAMERA"));
    actual.remove("org.cairn.wallet.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION");
    assertTrue("Unexpected permissions: " + actual, actual.isEmpty());
  }
}
