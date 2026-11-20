package org.cairn.wallet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

import com.google.zxing.BarcodeFormat;
import com.google.zxing.qrcode.QRCodeWriter;
import java.nio.ByteBuffer;
import org.junit.Test;

public final class QRDecoderTest {
  @Test public void longPairingCodeRoundTrips() throws Exception {
    String code = "cairn-wallet:1:" + "w8K6x6a0".repeat(220);
    var grid = new QRCodeWriter().encode(code, BarcodeFormat.QR_CODE, 640, 640);
    int width = grid.getWidth();
    int height = grid.getHeight();
    ByteBuffer padded = ByteBuffer.allocate((width + 8) * height);
    for (int y = 0; y < height; y++)
      for (int x = 0; x < width; x++)
        padded.put(y * (width + 8) + x, (byte) (grid.get(x, y) ? 0 : 255));
    assertEquals(code, QRDecoder.decode(padded, width, height, width + 8, 1));
  }

  @Test public void preflightRejectsOversizeAndTruncatedFrames() {
    assertThrows(IllegalArgumentException.class,
        () -> QRDecoder.decode(ByteBuffer.allocate(4), 2048, 2048, 2048, 1));
    assertThrows(IllegalArgumentException.class,
        () -> QRDecoder.decode(ByteBuffer.allocate(4), 4, 4, 4, 1));
  }
}
