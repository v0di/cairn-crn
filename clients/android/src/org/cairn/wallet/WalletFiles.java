package org.cairn.wallet;

import java.io.IOException;
import java.io.InputStream;
import java.util.Arrays;

final class WalletFiles {
    static byte[] readBackup(InputStream source) throws IOException {
        byte[] bytes = new byte[4097];
        int used = 0;
        while (used < bytes.length) {
            int read = source.read(bytes, used, bytes.length - used);
            if (read < 0) break;
            if (read == 0) throw new IOException("wallet-backup-read");
            used += read;
        }
        return Arrays.copyOf(bytes, used);
    }

    private WalletFiles() {}
}
