use cairn_rust::{RunResult, rpc};
use eframe::egui::{self, Color32, Rect, pos2, vec2};
use image::{ImageFormat, ImageReader, Limits};
use qrcode::{Color, QrCode};
use std::{io::Cursor, path::Path};

pub fn show(ui: &mut egui::Ui, payload: &str) -> bool {
    let Ok(code) = QrCode::new(payload.as_bytes()) else {
        return false;
    };
    let modules = code.width() + 8;
    let scale = ((ui.available_width().min(264.) / modules as f32).floor()).max(1.);
    let side = modules as f32 * scale;
    let (r, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
    let paint = ui.painter();
    paint.rect_filled(r, 0, Color32::WHITE);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == Color::Dark {
                let pt = pos2(
                    r.left() + (x + 4) as f32 * scale,
                    r.top() + (y + 4) as f32 * scale,
                );
                paint.rect_filled(
                    Rect::from_min_size(pt, vec2(scale, scale)),
                    0,
                    Color32::BLACK,
                );
            }
        }
    }
    true
}

pub fn read(path: &Path) -> RunResult<String> {
    let bytes = rpc::bounded(path, 12 * 1024 * 1024).map_err(|_| "image-read")?;
    let format = image::guess_format(&bytes).map_err(|_| "image-format")?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err("image-format".into());
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(32 * 1024 * 1024);
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    let reader = || {
        let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
        reader.limits(limits.clone());
        reader
    };
    let (w, h) = reader().into_dimensions().map_err(|_| "image-invalid")?;
    if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) {
        return Err("image-dimensions".into());
    }
    let pixels = reader().decode().map_err(|_| "image-invalid")?.into_luma8();
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, |x, y| {
            pixels.get_pixel(x as u32, y as u32).0[0]
        });
    let grids = prepared.detect_grids();
    let [code] = grids.as_slice() else {
        return Err(if grids.is_empty() {
            "qr-empty"
        } else {
            "qr-ambiguous"
        }
        .into());
    };
    let value = code.decode().map_err(|_| "qr-invalid")?.1;
    if value.is_empty() || value.len() > 2400 || value.chars().any(char::is_control) {
        return Err("qr-invalid".into());
    }
    Ok(value)
}
