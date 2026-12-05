use cairn::Network;
use eframe::egui::{self, Color32, RichText, Ui};

pub fn options() -> eframe::NativeOptions {
    let icon = image::load_from_memory(include_bytes!("../assets/cairn-app.png"))
        .ok()
        .map(|image| image.into_rgba8())
        .map(|image| egui::IconData {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([680.0, 690.0])
        .with_min_inner_size([400.0, 440.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

pub fn heading(ui: &mut Ui, name: &str, status: &str) {
    ui.heading(RichText::new(name).size(28.0).strong());
    ui.label(status);
    ui.add_space(12.0);
    ui.separator();
}

pub fn network(ui: &mut Ui, network: &mut Network) {
    egui::ComboBox::from_id_salt("network")
        .selected_text(network.name())
        .show_ui(ui, |ui| {
            for choice in [Network::Mainnet, Network::Testnet, Network::Regtest] {
                ui.selectable_value(network, choice, choice.name());
            }
        });
}

pub fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str) {
    let label = ui.label(label);
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    )
    .labelled_by(label.id);
}

pub fn error(ui: &mut Ui, error: &str) {
    if !error.is_empty() {
        let color = if ui.visuals().dark_mode {
            Color32::from_rgb(252, 166, 166)
        } else {
            Color32::from_rgb(156, 31, 31)
        };
        ui.colored_label(color, error);
    }
}
