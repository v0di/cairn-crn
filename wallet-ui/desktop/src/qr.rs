use cairn_rust::{RunResult, rpc};
use eframe::egui::{self, Color32, Rect, vec2};
use image::{ImageFormat, ImageReader, Limits};
use qrcode::{Color, QrCode};
use std::{io::Cursor, path::Path};

pub fn encode(payload: &str) -> RunResult<egui::ColorImage> {
    let code = QrCode::new(payload.as_bytes()).map_err(|_| "qr-encode")?;
    let modules = code.width() + 8;
    let mut image = egui::ColorImage::filled([modules, modules], Color32::WHITE);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == Color::Dark {
                image.pixels[(y + 4) * modules + x + 4] = Color32::BLACK;
            }
        }
    }
    Ok(image)
}

pub fn show(ui: &mut egui::Ui, texture: &egui::TextureHandle) {
    let modules = texture.size()[0] as f32;
    let pixels_per_point = ui.ctx().pixels_per_point();
    let scale = ((ui.available_width().min(280.) * pixels_per_point / modules).floor()).max(1.);
    let side = modules * scale / pixels_per_point;
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
    let pos = egui::pos2(
        (rect.left() * pixels_per_point).round() / pixels_per_point,
        (rect.top() * pixels_per_point).round() / pixels_per_point,
    );
    ui.painter().image(
        texture.id(),
        Rect::from_min_size(pos, rect.size()),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    );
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
