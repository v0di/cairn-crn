use cairn::Network;
use cairn::traffic::{Reading, Report};
use eframe::egui::{self, Color32, RichText, Ui};

pub fn options(app_icon: &[u8]) -> eframe::NativeOptions {
    let icon = image::load_from_memory(app_icon)
        .ok()
        .map(|image| image.into_rgba8())
        .map(|image| egui::IconData {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([650.0, 620.0])
        .with_min_inner_size([400.0, 440.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}

pub fn page(ui: &mut Ui, name: &str, status: &str, show: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .inner_margin(22.0);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
        ui.spacing_mut().interact_size.y = 28.0;
        ui.heading(RichText::new(name).size(28.0).strong());
        ui.label(RichText::new(status).weak());
        ui.separator();
        egui::ScrollArea::vertical().show(ui, show);
    });
}

pub fn primary(label: &'static str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
        .fill(Color32::from_rgb(23, 104, 94))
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

pub fn transfer_card(ui: &mut Ui, theme: crate::style::Theme, report: &Report, title: &str) {
    crate::style::card(ui, theme, 13, |ui| {
        ui.label(crate::style::heading(title, 17., theme.ink));
        readings(ui, theme, report.aggregate);
        for (endpoint, reading) in &report.endpoints {
            egui::CollapsingHeader::new(endpoint.to_string()).show(ui, |ui| {
                readings(ui, theme, *reading);
            });
        }
        ui.label(RichText::new("Encrypted TCP bytes for this session").color(theme.quiet));
    });
}

pub fn readings(ui: &mut Ui, theme: crate::style::Theme, reading: Reading) {
    use crate::style::{Icon, icon};
    for (label, glyph, bytes, rate) in [
        (
            "Download",
            Icon::Download,
            reading.total.downloaded,
            reading.per_second.map(|rate| rate.downloaded),
        ),
        (
            "Upload",
            Icon::Upload,
            reading.total.uploaded,
            reading.per_second.map(|rate| rate.uploaded),
        ),
    ] {
        crate::style::control_row(ui, |ui| {
            ui.spacing_mut().interact_size.y = 18.;
            let (slot, _) = ui.allocate_exact_size(egui::vec2(16., 16.), egui::Sense::hover());
            icon(ui.painter(), slot.center(), 15., glyph, theme.teal);
            let rate = rate.map_or_else(
                || "Measuring…".into(),
                |rate| format!("{}/s", cairn::traffic::format_bytes(rate)),
            );
            ui.label(format!("{label}  {rate}"));
            ui.label(
                RichText::new(format!("{} total", cairn::traffic::format_bytes(bytes)))
                    .color(theme.quiet),
            );
        });
    }
}
