use super::*;
use eframe::egui::{Align, Layout, Margin, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::Path,
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Overlay {
    Unlock,
    Lock,
    Wallets,
    Create,
    Restore,
    CopyBackup,
    Rename,
    Delete,
    NodeStatus,
    LocalNode,
    CreateNode,
    AddWallet,
    RenameLocalNode,
    RemoveLocalNode,
    RemoteNode,
    ConnectionDetails,
    Transaction,
    SavedNode,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) struct Preferences {
    pub(super) theme: u8,
    pub(super) idle_minutes: u64,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: 0,
            idle_minutes: 5,
        }
    }
}

impl Preferences {
    pub(super) fn load(root: &Path) -> Self {
        File::open(root.join("desktop-appearance.json"))
            .ok()
            .and_then(|file| serde_json::from_reader::<_, Self>(file.take(4096)).ok())
            .filter(|prefs| prefs.theme <= 2 && (1..=60).contains(&prefs.idle_minutes))
            .unwrap_or_default()
    }

    pub(super) fn save(self, root: &Path) -> RunResult<()> {
        save_json(root, "desktop-appearance.json", &self)
    }
}

pub(super) fn save_json(root: &Path, filename: &str, value: &impl Serialize) -> RunResult<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let stage = root.join(format!(
        ".{filename}-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root)?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&stage)?;
    let result = (|| {
        serde_json::to_writer(&mut file, value)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&stage, root.join(filename))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&stage);
    }
    result
}

pub(super) fn load_mark(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let pixels = image::load_from_memory(include_bytes!("../../assets/cairn-mark.png"))
        .ok()?
        .into_rgba8();
    let (width, height) = pixels.dimensions();
    Some(ctx.load_texture(
        "Cairn mountain",
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &pixels),
        egui::TextureOptions::LINEAR,
    ))
}

pub(super) fn network_name(network: &str) -> &str {
    match network {
        "mainnet" => "Mainnet",
        "testnet" => "Testnet",
        "regtest" => "Regtest",
        _ => network,
    }
}

pub(super) fn error_text(code: &str) -> String {
    match code {
        "wallet-password" | "wallet-open-or-password" => {
            "The wallet could not be unlocked with that password.".into()
        }
        "wallet-locked" => "Unlock your wallet to continue.".into(),
        "node-stopped" => "Start a local node to continue.".into(),
        "wallet-directory-unavailable" => {
            "Cairn could not read the wallet directory. Check it in Settings.".into()
        }
        "wallet-delete-recovery-required" => {
            "A wallet deletion was interrupted. Check the wallet directory before trying again."
                .into()
        }
        "connection-identity-locked" => "Unlock your wallet connection identity first.".into(),
        "local-node-name" => "Enter a node name with up to 48 characters.".into(),
        "local-node-catalog" => "Saved local profiles could not be read. Check desktop-nodes.json in the Cairn data directory.".into(),
        "node-file-type" | "archive-identity" => "Choose a folder containing a compatible Cairn chain.redb archive.".into(),
        "local-node-catalog-size" => "The saved local profile list is full.".into(),
        "stop-node-first" => "Stop the running node on this network before starting another local profile.".into(),
        _ => format!("Cairn could not complete the operation ({code})."),
    }
}

impl Page {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Send => "Send CRN",
            Self::Receive => "Receive CRN",
            Self::Activity => "Activity",
            Self::Network => "Network",
            Self::Mining => "Mining",
            Self::Settings => "Settings",
        }
    }
}

impl App {
    pub(super) fn open_overlay(&mut self, overlay: Overlay) {
        self.clear_credentials();
        self.overlay = Some(overlay);
        self.focus_password = matches!(overlay, Overlay::Unlock);
        self.wallet_error = None;
    }

    pub(super) fn clear_credentials(&mut self) {
        use zeroize::Zeroize;
        self.password.zeroize();
        self.show_password = false;
        if let Some((ctx, id)) = self.password_widget.take()
            && let Some(mut state) = egui::text_edit::TextEditState::load(&ctx, id)
        {
            state.clear_undoer();
            state.store(&ctx, id);
        }
    }

    pub(super) fn navigate(&mut self, page: Page) {
        if self.busy || page == self.page {
            return;
        }
        self.page = page;
        if matches!(page, Page::Send | Page::Receive | Page::Activity)
            && self.profile["locked"] != false
            && self.profile["hasWallet"] == true
        {
            self.open_overlay(Overlay::Unlock);
        }
    }

    pub(super) fn mark(&self, ui: &mut Ui, width: f32) {
        if let Some(mark) = &self.allocation {
            ui.add(
                egui::Image::new((mark.id(), vec2(width, width * 0.5625)))
                    .alt_text("CAIRN mountain"),
            );
        }
    }

    fn nav(&mut self, ui: &mut Ui, theme: Theme, compact: bool) {
        ui.horizontal(|ui| {
            egui::Frame::new()
                .fill(style::rgb(0xf2f6fd))
                .corner_radius(style::CONTROL_RADIUS)
                .inner_margin(6)
                .show(ui, |ui| self.mark(ui, if compact { 25. } else { 32. }));
            if !compact {
                ui.label(heading("CAIRN", 21., theme.ink));
            }
        });
        ui.add_space(18.);
        for (page, glyph) in [
            (Page::Overview, Icon::Dashboard),
            (Page::Activity, Icon::Activity),
            (Page::Network, Icon::Network),
            (Page::Mining, Icon::Cpu),
            (Page::Settings, Icon::Settings),
        ] {
            if page == Page::Network {
                ui.add_space(15.);
                ui.separator();
                ui.add_space(9.);
            }
            let active = page == self.page
                || page == Page::Overview && matches!(self.page, Page::Send | Page::Receive);
            let ink = if active { theme.teal } else { theme.quiet };
            let (bounds, response) = ui.allocate_exact_size(
                vec2(ui.available_width().max(40.), 44.),
                egui::Sense::click(),
            );
            if (ui.is_enabled() && response.hovered()) || active {
                let base = if active { theme.selected } else { theme.fill };
                let fill = if response.hovered() {
                    theme.hover_fill(base)
                } else {
                    base
                };
                ui.painter()
                    .rect_filled(bounds, style::CONTROL_RADIUS, fill);
            }
            if response.has_focus() {
                ui.painter().rect_stroke(
                    bounds,
                    style::CONTROL_RADIUS,
                    egui::Stroke::new(2., theme.teal),
                    egui::StrokeKind::Inside,
                );
            }
            let center = if compact {
                bounds.center()
            } else {
                pos2(bounds.left() + 21., bounds.center().y)
            };
            style::icon(ui.painter(), center, 21., glyph, ink);
            if !compact {
                ui.painter().text(
                    pos2(bounds.left() + 40., center.y),
                    egui::Align2::LEFT_CENTER,
                    page.name(),
                    egui::FontId::new(14., egui::FontFamily::Name("heading".into())),
                    ink,
                );
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), page.name())
            });
            if response.on_hover_text(page.name()).clicked() {
                self.navigate(page);
            }
            ui.add_space(2.);
        }
    }

    fn header(&mut self, ui: &mut Ui, theme: Theme, compact: bool) {
        ui.horizontal(|ui| {
            let payment = matches!(self.page, Page::Send | Page::Receive);
            let show_title = !payment || ui.available_width() >= 410.;
            if payment
                && action(ui, theme, "Back", None, false, vec2(0., 32.))
                    .on_hover_text("Back to overview")
                    .clicked()
            {
                self.navigate(Page::Overview);
            }
            if show_title {
                ui.label(heading(
                    self.page.name(),
                    if compact { 15. } else { 21. },
                    theme.ink,
                ));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (glyph, hint) = if self.hidden {
                    (Icon::EyeOff, "Show amounts")
                } else {
                    (Icon::Eye, "Hide amounts")
                };
                if icon_button(ui, theme, glyph, hint, theme.ink, vec2(36., 35.)).clicked() {
                    self.hidden = !self.hidden;
                }
                if ui
                    .add_enabled_ui(self.profile["hasWallet"] == true, |ui| {
                        let (glyph, hint) = if self.profile["locked"] == false {
                            (Icon::LockOpen, "Lock wallet")
                        } else {
                            (Icon::Lock, "Unlock wallet")
                        };
                        icon_button(ui, theme, glyph, hint, theme.ink, vec2(36., 35.))
                    })
                    .inner
                    .clicked()
                {
                    self.open_overlay(if self.profile["locked"] == false {
                        Overlay::Lock
                    } else {
                        Overlay::Unlock
                    });
                }
                if self.connection_indicator(ui, theme).clicked() {
                    self.open_overlay(Overlay::NodeStatus);
                }
                let name = self.profile["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Choose wallet");
                let wallet = if compact {
                    icon_button(
                        ui,
                        theme,
                        Icon::Wallet,
                        "Choose wallet",
                        theme.ink,
                        vec2(36., 35.),
                    )
                } else {
                    let summary: String = name.chars().take(17).collect();
                    let summary = if name.chars().count() > 17 {
                        format!("{summary}…")
                    } else {
                        summary
                    };
                    action(
                        ui,
                        theme,
                        &summary,
                        Some(Icon::Wallet),
                        false,
                        vec2(142., 37.),
                    )
                    .on_hover_text("Choose wallet")
                };
                if wallet.clicked() {
                    self.open_overlay(Overlay::Wallets);
                }
            });
        });
    }

    fn connection_indicator(&self, ui: &mut Ui, t: Theme) -> egui::Response {
        let (status, color) = match self.node["state"].as_str() {
            Some("connected") => ("Connected", t.green),
            Some("disconnected") => ("Offline", t.red),
            _ if self.profile["endpoint"].is_string() => ("Checking", t.amber),
            _ => ("No node", t.quiet),
        };
        let saved = self.profile["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row["active"] == true);
        let kind = if self.node["nodeType"] == "local" {
            Some(("Local node", Icon::Network))
        } else if self.node["nodeType"] == "wallet" || saved {
            Some(("Wallet endpoint", Icon::Lightning))
        } else {
            None
        };
        let (bounds, response) = ui.allocate_exact_size(vec2(109., 46.), egui::Sense::click());
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(bounds, style::CONTROL_RADIUS, t.hover_fill(t.fill));
        }
        let net = network_name(&self.network);
        let left = bounds.left() + 4.;
        let y = bounds.center().y;
        let paint = ui.painter();
        paint.text(
            pos2(left, y - 14.),
            egui::Align2::LEFT_CENTER,
            net,
            egui::FontId::new(12., egui::FontFamily::Name("heading".into())),
            t.ink,
        );
        paint.circle_filled(pos2(left + 6., y), 3.2, color);
        paint.text(
            pos2(left + 16., y),
            egui::Align2::LEFT_CENTER,
            status,
            egui::FontId::proportional(11.),
            t.ink,
        );
        if let Some((kind, glyph)) = kind {
            style::icon(paint, pos2(left + 6., y + 14.), 12., glyph, t.quiet);
            paint.text(
                pos2(left + 16., y + 14.),
                egui::Align2::LEFT_CENTER,
                kind,
                egui::FontId::proportional(10.5),
                t.quiet,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled(),
                format!("{net}, {status}"),
            )
        });
        response.on_hover_text("Chain synchronization details")
    }

    fn toast(&self, ctx: &egui::Context, t: Theme) {
        let Some((start, text, error)) = &self.notice else {
            return;
        };
        let age = start.elapsed().as_secs_f32();
        if age >= 6. {
            return;
        }
        egui::Area::new(egui::Id::unique("system-message"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0., -13.))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                t.apply(ui);
                ui.set_opacity((6. - age).clamp(0., 1.));
                ui.set_max_width((ctx.content_rect().width() - 34.).min(525.));
                egui::Frame::new()
                    .fill(t.paper)
                    .stroke(egui::Stroke::new(1., t.line))
                    .corner_radius(style::CARD_RADIUS)
                    .inner_margin(Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        style::signal(ui, t, text, if *error { t.red } else { t.green }, 13.)
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(if age > 5. { 33 } else { 250 }));
    }

    pub(super) fn shell(&mut self, ui: &mut Ui, t: Theme) {
        let ctx = ui.ctx().clone();
        t.apply(ui);
        ui.painter().rect_filled(ui.max_rect(), 0, t.canvas);
        let compact = ui.available_width() < 960.;
        let compact_header = ui.available_width() < 1020.;
        if self.overlay.is_some() {
            ui.disable();
        }
        egui::Panel::left("navigation")
            .exact_size(if compact { 60. } else { 196. })
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(t.paper)
                    .stroke(egui::Stroke::new(1., t.line))
                    .inner_margin(Margin::symmetric(if compact { 10 } else { 20 }, 20)),
            )
            .show(ui, |ui| self.nav(ui, t, compact));
        egui::Panel::top("wallet header")
            .exact_size(59.)
            .frame(
                egui::Frame::new()
                    .fill(t.paper)
                    .stroke(egui::Stroke::new(1., t.line))
                    .inner_margin(Margin::symmetric(if compact_header { 14 } else { 32 }, 10)),
            )
            .show(ui, |ui| self.header(ui, t, compact_header));
        self.mining_banner(ui, t);
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("wallet-screen", self.page.name()))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(1250.);
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(width, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(width);
                                egui::Frame::new()
                                    .inner_margin(Margin::symmetric(
                                        if compact { 14 } else { 32 },
                                        18,
                                    ))
                                    .show(ui, |ui| {
                                        ui.add_enabled_ui(!self.busy, |ui| self.screen(ui, t))
                                    });
                            },
                        )
                    });
                });
        });
        let locked = self.overlay == Some(Overlay::Unlock);
        if locked {
            backdrop::blur(ui.painter(), ctx.content_rect());
        }
        self.dialogs(&ctx, t);
        if !locked {
            self.toast(&ctx, t);
        }
    }
}

pub(super) fn icon_button(
    ui: &mut Ui,
    t: Theme,
    glyph: Icon,
    label: &str,
    color: Color32,
    size: egui::Vec2,
) -> egui::Response {
    let (bounds, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let eye = matches!(glyph, Icon::Eye | Icon::EyeOff);
    if ui.is_enabled() && response.hovered() && !matches!(glyph, Icon::Copy) {
        ui.painter()
            .rect_filled(bounds, style::CONTROL_RADIUS, t.hover_fill(t.fill));
    } else if !eye && !matches!(glyph, Icon::Copy) && size.x >= 36. {
        ui.painter()
            .rect_filled(bounds, style::CONTROL_RADIUS, t.fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            bounds,
            style::CONTROL_RADIUS,
            egui::Stroke::new(2., t.teal),
            egui::StrokeKind::Inside,
        );
    }
    style::icon(
        ui.painter(),
        bounds.center(),
        if size.x < 30. { 14. } else { 21. },
        glyph,
        if response.hovered() && matches!(glyph, Icon::Copy) {
            t.teal
        } else {
            color
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    response.on_hover_text(label)
}
