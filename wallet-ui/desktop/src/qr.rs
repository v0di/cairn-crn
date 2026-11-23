use cairn_rust::RunResult;
use eframe::egui::{self, Color32, Rect, vec2};
use qrcode::{Color, QrCode};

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
