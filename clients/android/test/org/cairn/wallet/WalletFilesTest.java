package org.cairn.wallet;

import java.io.ByteArrayInputStream;
import org.junit.Test;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

public class WalletFilesTest {
    @Test public void boundedReadKeepsValidBytesAndDetectsOversize() throws Exception {
        byte[] envelope = {12, 3, -8, 20};
        assertArrayEquals(envelope, WalletFiles.readBackup(new ByteArrayInputStream(envelope)));
        ByteArrayInputStream large = new ByteArrayInputStream(new byte[131072]);
        assertEquals(4097, WalletFiles.readBackup(large).length);
        assertEquals(131072 - 4097, large.available());
    }
}
