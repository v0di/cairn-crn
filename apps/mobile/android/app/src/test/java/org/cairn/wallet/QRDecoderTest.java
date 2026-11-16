package org.cairn.wallet;

import static org.junit.Assert.*;

import com.google.zxing.BarcodeFormat;
import com.google.zxing.qrcode.QRCodeWriter;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.Random;
import org.junit.Test;

public class QRDecoderTest {
  private ByteBuffer frame(String value, int size, int stride, int pixelStride, int rotate)
      throws Exception {
    var matrix = new QRCodeWriter().encode(value, BarcodeFormat.QR_CODE, size, size);
    byte[] image = new byte[size * stride + 7];
    Arrays.fill(image, (byte) 255);
    for (int y = 0; y < size; y++)
      for (int x = 0; x < size; x++) {
        int sx = x, sy = y;
        for (int i = 0; i < rotate; i++) {
          int next = size - 1 - sy;
          sy = sx;
          sx = next;
        }
        image[7 + y * stride + x * pixelStride] = (byte) (matrix.get(sx, sy) ? 0 : 255);
      }
    ByteBuffer source = ByteBuffer.wrap(image);
    source.position(7);
    return source;
  }

  @Test
  public void decodesIndependentlyGeneratedJavascriptPngPixels() throws Exception {
    for (String kind : new String[] {"address", "pairing"}) {
      try (var input = getClass().getResourceAsStream("/qr-" + kind + ".pgm")) {
        assertNotNull(input);
        var output = new java.io.ByteArrayOutputStream();
        byte[] buffer = new byte[1024];
        int count;
        while ((count = input.read(buffer)) != -1) {
          output.write(buffer, 0, count);
          assertTrue(output.size() <= 102415);
        }
        byte[] image = output.toByteArray();
        assertEquals(102415, image.length);
        assertEquals(
            "P5\n320 320\n255\n",
            new String(image, 0, 15, java.nio.charset.StandardCharsets.US_ASCII));
        String decoded =
            QRDecoder.decode(ByteBuffer.wrap(image, 15, 102400).slice(), 320, 320, 320, 1);
        if (kind.equals("address"))
          assertEquals(
              "rcrn1d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a85200d3e",
              decoded);
        else
          assertEquals(
              "{\"type\":\"cairn-pair\",\"version\":1,\"network\":\"regtest\",\"endpoint\":\"https://localhost:39491\",\"code\":\"abababababababababababababababab\",\"expires\":1800000600000}",
              decoded);
      }
    }
  }

  @Test
  public void decodesRotatedPaddedAndInterleavedFrames() throws Exception {
    String value = "rcrn1" + "0123456789abcdef".repeat(4) + "12345678";
    for (int rotate = 0; rotate < 4; rotate++)
      for (int pixel = 1; pixel <= 2; pixel++) {
        int stride = 320 * pixel + 16;
        assertEquals(
            value,
            QRDecoder.decode(frame(value, 320, stride, pixel, rotate), 320, 320, stride, pixel));
      }
  }

  @Test
  public void decodesPairingDataWithoutChangingItsBytes() throws Exception {
    String value =
        "cairn-pair://v1?endpoint=https%3A%2F%2Flocalhost%3A39491&code="
            + "ab".repeat(16)
            + "&network=regtest&expires=1800000600000";
    assertEquals(value, QRDecoder.decode(frame(value, 400, 400, 1, 0), 400, 400, 400, 1));
  }

  @Test
  public void rejectsOversizedPayloadAndMalformedPlanes() throws Exception {
    assertThrows(
        IllegalArgumentException.class,
        () -> QRDecoder.decode(frame("x".repeat(1500), 600, 600, 1, 0), 600, 600, 600, 1));
    assertThrows(
        IllegalArgumentException.class,
        () -> QRDecoder.decode(ByteBuffer.allocate(1), 10000, 10000, 10000, 1));
    assertThrows(
        IllegalArgumentException.class,
        () -> QRDecoder.decode(ByteBuffer.allocate(1), 10, 10, 10, 1));
    assertThrows(
        IllegalArgumentException.class,
        () -> QRDecoder.decode(ByteBuffer.allocate(100), 10, 10, 10, 2));
    assertThrows(IllegalArgumentException.class, () -> QRDecoder.decode(null, 1, 1, 1, 1));
  }

  @Test
  public void blankAndSeededNoiseFramesDoNotCrashOrAllocateUnboundedOutput() {
    byte[] blank = new byte[128 * 128];
    Arrays.fill(blank, (byte) 255);
    assertNull(QRDecoder.decode(ByteBuffer.wrap(blank), 128, 128, 128, 1));
    Random random = new Random(180013);
    for (int i = 0; i < 100; i++) {
      random.nextBytes(blank);
      String value = QRDecoder.decode(ByteBuffer.wrap(blank), 128, 128, 128, 1);
      assertTrue(value == null || value.length() <= 1024);
    }
  }
}
