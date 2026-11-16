package org.cairn.wallet;

import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.ReaderException;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.Collections;

/** Bounded QR-only decoder. Images are transient; this class has no file or network access. */
public final class QRDecoder {
  public static final int MAX_PIXELS = 1920 * 1080;

  private QRDecoder() {}

  public static String decode(
      ByteBuffer source, int width, int height, int rowStride, int pixelStride) {
    if (source == null
        || width < 1
        || height < 1
        || (long) width * height > MAX_PIXELS
        || width > 2048
        || height > 2048
        || pixelStride < 1
        || pixelStride > 4
        || rowStride < (long) width * pixelStride)
      throw new IllegalArgumentException("Invalid camera frame");
    long required = (long) (height - 1) * rowStride + (long) (width - 1) * pixelStride + 1;
    if (required > source.remaining()) throw new IllegalArgumentException("Truncated camera frame");
    byte[] luminance = new byte[width * height];
    try {
      int offset = source.position();
      for (int y = 0; y < height; y++) {
        for (int x = 0; x < width; x++)
          luminance[y * width + x] = source.get(offset + y * rowStride + x * pixelStride);
      }
      var image =
          new PlanarYUVLuminanceSource(luminance, width, height, 0, 0, width, height, false);
      var reader = new QRCodeReader();
      try {
        String value =
            reader
                .decode(
                    new BinaryBitmap(new HybridBinarizer(image)),
                    Collections.singletonMap(DecodeHintType.TRY_HARDER, true))
                .getText();
        if (value.length() > 1024)
          throw new IllegalArgumentException("QR data exceeds 1024 characters");
        return value;
      } catch (ReaderException noCode) {
        return null;
      } finally {
        reader.reset();
      }
    } finally {
      Arrays.fill(luminance, (byte) 0);
    }
  }
}
