//! Bounded, local PNG and JPEG input. Payloads are still validated by the wallet core.
use std::{io::Cursor, path::Path};

use cairn_rust::{RunResult, rpc};
use image::{ImageFormat, ImageReader, Limits};

pub fn file(path: &Path) -> RunResult<String> {
    let bytes = rpc::bounded(path, 12 * 1024 * 1024).map_err(|_| "qr-image-open")?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> RunResult<String> {
    const SIDE: u32 = 2048;
    let format = image::guess_format(bytes).map_err(|_| "qr-image-format")?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err("qr-image-format".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(SIDE);
    limits.max_image_height = Some(SIDE);
    limits.max_alloc = Some(32 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits.clone());
    let (width, height) = reader.into_dimensions().map_err(|_| "qr-image-invalid")?;
    if !(1..=SIDE).contains(&width) || !(1..=SIDE).contains(&height) {
        return Err("qr-image-dimensions".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let pixels = reader
        .decode()
        .map_err(|_| "qr-image-invalid")?
        .into_luma8();
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(width as usize, height as usize, |x, y| {
            pixels.get_pixel(x as u32, y as u32).0[0]
        });
    let grids = prepared.detect_grids();
    let [grid] = grids.as_slice() else {
        return Err(if grids.is_empty() {
            "qr-code-missing"
        } else {
            "qr-code-multiple"
        }
        .into());
    };
    let (_, payload) = grid.decode().map_err(|_| "qr-code-invalid")?;
    if payload.is_empty() || payload.len() > 2400 || payload.chars().any(char::is_control) {
        return Err("qr-code-payload".into());
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, ImageBuffer, Luma};
    use qrcode::{Color, QrCode};

    #[test]
    fn decodes_a_png_and_rejects_invalid_or_excessive_images() {
        let expected = "rcrn1test-image-content";
        let code = QrCode::new(expected).unwrap();
        let side = (code.width() as u32 + 8) * 8;
        let image = ImageBuffer::from_fn(side, side, |x, y| {
            let x = (x / 8).checked_sub(4);
            let y = (y / 8).checked_sub(4);
            let dark = x.zip(y).is_some_and(|(x, y)| {
                (x as usize) < code.width()
                    && (y as usize) < code.width()
                    && code[(x as usize, y as usize)] == Color::Dark
            });
            Luma([if dark { 0u8 } else { 255 }])
        });
        let mut output = Cursor::new(Vec::new());
        image.write_to(&mut output, ImageFormat::Png).unwrap();
        assert_eq!(decode(output.get_ref()).unwrap(), expected);
        assert!(decode(b"invalid image").is_err());
        let mut output = Cursor::new(Vec::new());
        GrayImage::new(2049, 1)
            .write_to(&mut output, ImageFormat::Png)
            .unwrap();
        assert!(decode(output.get_ref()).is_err());
    }
}
