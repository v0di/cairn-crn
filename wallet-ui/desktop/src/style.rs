use eframe::egui::{
    self, Color32, FontData, FontFamily, FontId, Margin, Pos2, Rect, RichText, Stroke, StrokeKind,
    Ui, Vec2, vec2,
};
use std::time::{Duration, Instant};
use std::{ops::RangeInclusive, sync::Arc};

#[derive(Default)]
pub struct Notice(Option<(Instant, String, Color32)>);

impl Notice {
    pub fn set(&mut self, message: impl Into<String>, color: Color32) {
        self.0 = Some((Instant::now(), message.into(), color));
    }

    pub fn show(&mut self, ctx: &egui::Context, theme: Theme) {
        let Some((start, text, color)) = self.0.as_ref() else {
            return;
        };
        let age = start.elapsed().as_secs_f32();
        if age >= 6. {
            self.0 = None;
            return;
        }
        toast(ctx, theme, text, *color, age);
    }
}

pub fn toast(ctx: &egui::Context, theme: Theme, text: &str, color: Color32, age: f32) {
    if age >= 6. {
        return;
    }
    egui::Area::new(egui::Id::unique("system-message"))
        .anchor(egui::Align2::CENTER_BOTTOM, vec2(0., -13.))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            theme.apply(ui);
            ui.set_opacity((6. - age).clamp(0., 1.));
            ui.set_max_width((ctx.content_rect().width() - 34.).min(525.));
            egui::Frame::new()
                .fill(theme.paper)
                .stroke(Stroke::new(1., theme.line))
                .corner_radius(CARD_RADIUS)
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| signal(ui, theme, text, color, 13.));
        });
    ctx.request_repaint_after(if age > 5. {
        Duration::from_millis(33)
    } else {
        Duration::from_secs_f32(5. - age)
    });
}

pub const CONTROL_RADIUS: u8 = 7;
pub const CARD_RADIUS: u8 = 11;

pub fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub canvas: Color32,
    pub paper: Color32,
    pub fill: Color32,
    pub ink: Color32,
    pub quiet: Color32,
    pub line: Color32,
    pub teal: Color32,
    pub action: Color32,
    pub action_ink: Color32,
    pub selected: Color32,
    pub green: Color32,
    pub amber: Color32,
    pub red: Color32,
    pub balance_fill: Color32,
    pub balance_ink: Color32,
    pub balance_quiet: Color32,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        let colors = if dark {
            [
                0x131e27, 0x1b2a34, 0x263944, 0xf4f6f5, 0xb4c3c6, 0x374c58, 0xa4dbec, 0xa4dbec,
                0x152b37, 0x294856, 0x8cdbac, 0xf0d28a, 0xffb7b6, 0x243d4b,
            ]
        } else {
            [
                0xf5f4ef, 0xfffefa, 0xeaece7, 0x192e38, 0x53636b, 0xd9ded9, 0x215b72, 0x174f66,
                0xffffff, 0xdfeaec, 0x1b693e, 0x7b560a, 0x9d353b, 0xdcebee,
            ]
        };
        let [
            canvas,
            paper,
            fill,
            ink,
            quiet,
            line,
            teal,
            action,
            action_ink,
            selected,
            green,
            amber,
            red,
            balance_fill,
        ] = colors.map(rgb);
        Self {
            dark,
            canvas,
            paper,
            fill,
            ink,
            quiet,
            line,
            teal,
            action,
            action_ink,
            selected,
            green,
            amber,
            red,
            balance_fill,
            balance_ink: ink,
            balance_quiet: quiet,
        }
    }

    pub fn hover_fill(self, base: Color32) -> Color32 {
        base.lerp_to_gamma(self.teal, 0.20)
    }

    pub fn apply(self, ui: &mut Ui) {
        let style = ui.style_mut();
        style.spacing.item_spacing = vec2(10., 8.);
        style.spacing.interact_size.y = 36.;
        style.spacing.slider_rail_height = 5.;
        style.spacing.button_padding = vec2(14., 7.);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.));
        let mut visual = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visual.panel_fill = self.canvas;
        visual.window_fill = self.paper;
        visual.extreme_bg_color = self.paper;
        visual.override_text_color = Some(self.ink);
        visual.hyperlink_color = self.teal;
        visual.selection.bg_fill = self.selected;
        visual.selection.stroke = Stroke::new(1.8, self.teal);
        for widget in [
            &mut visual.widgets.inactive,
            &mut visual.widgets.noninteractive,
            &mut visual.widgets.hovered,
            &mut visual.widgets.active,
            &mut visual.widgets.open,
        ] {
            widget.weak_bg_fill = self.paper;
            widget.bg_fill = self.fill;
            widget.bg_stroke = Stroke::new(1., self.line);
            widget.fg_stroke = Stroke::new(1.4, self.ink);
            widget.corner_radius = CONTROL_RADIUS.into();
        }
        visual.widgets.hovered.weak_bg_fill = self.hover_fill(self.fill);
        visual.widgets.hovered.bg_fill = self.hover_fill(self.fill);
        visual.widgets.hovered.bg_stroke = Stroke::new(1., self.line);
        visual.widgets.active.weak_bg_fill = self.selected;
        visual.widgets.active.bg_stroke = Stroke::new(1.5, self.teal);
        style.visuals = visual;
    }
}

pub fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Inter Semibold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/Inter-SemiBold.ttf"
        ))),
    );
    let proportional = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    proportional.insert(0, "Inter".into());
    let mut semibold = proportional.clone();
    semibold.insert(0, "Inter Semibold".into());
    fonts
        .families
        .insert(FontFamily::Name("heading".into()), semibold);
    fonts.font_data.insert(
        "Phosphor Fill".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/Phosphor-Fill.ttf"
        ))),
    );
    fonts.families.insert(
        FontFamily::Name("icons".into()),
        vec!["Phosphor Fill".into()],
    );
    ctx.set_fonts(fonts);
}

pub fn heading(text: impl Into<String>, size: f32, ink: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Name("heading".into())))
        .color(ink)
}

pub fn headline(ui: &mut Ui, theme: Theme, title: &str) {
    let response = ui.label(heading(title, 30., theme.ink));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    ui.add_space(9.);
}

pub fn figure(text: impl Into<String>, size: f32, ink: Color32) -> RichText {
    heading(text, size, ink)
}

pub fn panel(ui: &mut Ui, theme: Theme, fill: Color32, padding: i8, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1., theme.line))
        .corner_radius(CARD_RADIUS)
        .inner_margin(padding)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

pub fn control_row<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        ui.horizontal_wrapped(body)
    })
    .inner
}

pub fn split<T>(
    ui: &mut Ui,
    state: &mut T,
    breakpoint: f32,
    left_fraction: f32,
    left: impl FnOnce(&mut T, &mut Ui),
    right: impl FnOnce(&mut T, &mut Ui),
) {
    let width = ui.available_width();
    if width < breakpoint {
        left(state, ui);
        ui.add_space(8.);
        right(state, ui);
        return;
    }
    ui.horizontal_top(|ui| {
        let available = (width - 16.).max(0.);
        ui.spacing_mut().item_spacing.x = 16.;
        let left_width = available * left_fraction;
        ui.allocate_ui_with_layout(
            vec2(left_width, 0.),
            egui::Layout::top_down(egui::Align::Min),
            |column| {
                column.set_width(left_width);
                left(state, column);
            },
        );
        let right_width = available - left_width;
        ui.allocate_ui_with_layout(
            vec2(right_width, 0.),
            egui::Layout::top_down(egui::Align::Min),
            |column| {
                column.set_width(right_width);
                right(state, column);
            },
        );
    });
}

pub fn amount(ui: &mut Ui, value: String, size: f32, ink: Color32, unit_ink: Color32) {
    let unit = "CRN";
    let unit_size = 15.;
    let font = FontFamily::Name("heading".into());
    let measure = |text: &str, size| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), FontId::new(size, font.clone()), ink)
            .size()
            .x
    };
    let available =
        ui.available_width() - measure(unit, unit_size) - ui.spacing().item_spacing.x - 3.;
    let scale = (available / measure(&value, size).max(1.)).min(1.);
    ui.horizontal(|ui| {
        ui.label(heading(value, (size * scale).max(16.), ink));
        ui.label(heading(unit, unit_size, unit_ink));
    });
}

pub fn signal(ui: &mut Ui, theme: Theme, label: &str, hue: Color32, size: f32) {
    let gap = 15.;
    let text = ui.painter().layout(
        label.to_owned(),
        FontId::proportional(size),
        theme.ink,
        (ui.available_width() - gap).max(14.),
    );
    let (bounds, response) = ui.allocate_exact_size(
        vec2(text.size().x + gap, text.size().y.max(size)),
        egui::Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
    ui.painter()
        .circle_filled(bounds.min + vec2(3.5, size * 0.57), 3.5, hue);
    ui.painter()
        .galley(bounds.min + vec2(gap, 0.), text, theme.ink);
}

pub fn card(ui: &mut Ui, theme: Theme, padding: i8, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(theme.paper)
        .stroke(Stroke::new(1., theme.line))
        .corner_radius(CARD_RADIUS)
        .inner_margin(Margin::same(padding))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

/// Reserve a cell for each live value so adjacent controls stay in place.
pub fn metrics(ui: &mut Ui, theme: Theme, readings: &[(&str, String)], minimum: f32) {
    if readings.is_empty() {
        return;
    }
    let columns = ((ui.available_width() / minimum) as usize).clamp(1, readings.len());
    for row in readings.chunks(columns) {
        ui.columns(columns, |cells| {
            for (cell, (label, value)) in cells.iter_mut().zip(row) {
                cell.spacing_mut().item_spacing.y = 3.;
                cell.label(RichText::new(*label).size(12.).color(theme.quiet));
                cell.add(egui::Label::new(figure(value, 16., theme.ink)).truncate())
                    .on_hover_text(value);
            }
        });
    }
}

pub fn reading(ui: &mut Ui, theme: Theme, label: &str, value: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(13.).color(theme.quiet));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(heading(value, 13., theme.ink)).truncate())
                    .on_hover_text(value);
            });
        });
    });
}

pub fn identity(ui: &mut Ui, theme: Theme, label: &str, value: &str) -> bool {
    let display = short_identity(value);
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 24.;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(13.).color(theme.quiet));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (slot, button) = ui.allocate_exact_size(vec2(25., 25.), egui::Sense::click());
                let description = format!("Copy {label}");
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &description)
                });
                let color = if button.hovered() || button.has_focus() {
                    theme.teal
                } else {
                    theme.quiet
                };
                icon(ui.painter(), slot.center(), 15., Icon::Copy, color);
                let font = FontId::monospace(12.);
                let width = ui
                    .painter()
                    .layout_no_wrap(display.clone(), font, theme.ink)
                    .size()
                    .x;
                let available = ui.available_width().max(16.);
                ui.add_sized(
                    vec2(width.min(available), 24.),
                    egui::Label::new(RichText::new(display).monospace().size(12.)).truncate(),
                )
                .on_hover_text(value);
                if button.on_hover_text(description).clicked() {
                    ui.ctx().copy_text(value.to_owned());
                    true
                } else {
                    false
                }
            })
            .inner
        })
        .inner
    })
    .inner
}

pub fn short_identity(value: &str) -> String {
    if value.len() > 28 && value.is_ascii() {
        format!("{}…{}", &value[..12], &value[value.len() - 12..])
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
#[test]
fn bottom_notice_expires_without_a_new_frame_triggering_it_again() {
    let ctx = egui::Context::default();
    let theme = Theme::new(false);
    let mut notice = Notice::default();
    notice.set("Payment submitted", theme.green);
    let paint = |notice: &mut Notice| {
        crate::headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 600.))),
                ..Default::default()
            },
            |ui| notice.show(ui.ctx(), theme),
        )
    };
    let _ = paint(&mut notice);
    let output = paint(&mut notice);
    assert!(
        output
            .shapes
            .iter()
            .any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
        if text.galley.text()=="Payment submitted" && text.pos.y > 500.))
    );
    notice.0.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(7);
    let _ = paint(&mut notice);
    assert!(notice.0.is_none());
}

#[cfg(test)]
#[test]
fn adjacent_controls_keep_a_subtle_gutter() {
    let ctx = egui::Context::default();
    fonts(&ctx);
    let _ = crate::headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(500., 360.),
            )),
            ..Default::default()
        },
        |ui| {
            let theme = Theme::new(false);
            theme.apply(ui);
            let (first, second) = control_row(ui, |ui| {
                let all = action(ui, theme, "All", None, true, vec2(80., 33.));
                let sent = action(ui, theme, "Sent", None, false, vec2(80., 33.));
                (all.rect, sent.rect)
            })
            .inner;
            let gap = second.left() - first.right();
            assert!(
                (7.9..=8.1).contains(&gap),
                "unexpected adjacent-control gap {gap}"
            );
        },
    );
}

#[derive(Clone, Copy)]
pub enum Icon {
    Dashboard,
    Activity,
    Wallet,
    Network,
    NetworkOff,
    Lightning,
    LightningOff,
    Download,
    Upload,
    Cpu,
    Folder,
    Settings,
    Send,
    Receive,
    Reward,
    Scan,
    Eye,
    EyeOff,
    Lock,
    LockOpen,
    Backup,
    More,
    Trash,
    Copy,
    Pencil,
    Plus,
}

impl Icon {
    // Phosphor Web 2.1.2 Fill code points. Android uses the same font and map.
    fn codepoint(self) -> char {
        match self {
            Self::Dashboard => '\u{e464}', // squares-four
            Self::Activity => '\u{e3ec}',  // receipt
            Self::Wallet => '\u{e68a}',
            Self::Network => '\u{edde}',
            Self::NetworkOff => '\u{eddc}', // network-slash
            Self::Lightning => '\u{e2de}',
            Self::LightningOff => '\u{e2e0}', // lightning-slash
            Self::Download => '\u{e20a}',
            Self::Upload => '\u{e4be}',
            Self::Cpu => '\u{e610}',
            Self::Folder => '\u{e256}',   // folder-open
            Self::Settings => '\u{e434}', // sliders-horizontal
            Self::Send => '\u{e522}',     // arrow-fat-line-up
            Self::Receive => '\u{e51c}',  // arrow-fat-line-down
            Self::Reward => '\u{e1da}',   // cube
            Self::Scan => '\u{ebb6}',
            Self::Eye => '\u{e220}',
            Self::EyeOff => '\u{e224}',   // eye-slash
            Self::Lock => '\u{e308}',     // lock-simple
            Self::LockOpen => '\u{e30a}', // lock-simple-open
            Self::Backup => '\u{e010}',   // tray-arrow-down
            Self::Trash => '\u{e4a6}',
            Self::Copy => '\u{e1ca}',
            Self::More => '\u{e204}', // dots-three
            Self::Pencil => '\u{e3b4}',

            Self::Plus => '\u{e3d4}',
        }
    }
}

fn icon_layout(p: &egui::Painter, extent: f32, glyph: Icon, color: Color32) -> Arc<egui::Galley> {
    p.layout_no_wrap(
        glyph.codepoint().to_string(),
        FontId::new(extent, FontFamily::Name("icons".into())),
        color,
    )
}

pub fn icon(p: &egui::Painter, center: Pos2, extent: f32, glyph: Icon, color: Color32) {
    let galley = icon_layout(p, extent, glyph, color);
    // Center the visible shape in its slot, independent of the font's baseline.
    let offset = galley.mesh_bounds.center().to_vec2();
    p.galley(center - offset, galley, color);
}
pub fn copy_value(ui: &mut Ui, theme: Theme, value: &str, description: &str) -> bool {
    ui.horizontal(|ui| {
        let font = FontId::monospace(13.);
        let text_size = ui
            .painter()
            .layout_no_wrap(value.to_owned(), font, theme.ink)
            .size();
        let copy_width = 24.;
        let available_width = ui.available_width() - copy_width - ui.spacing().item_spacing.x;
        let width = text_size.x.min(available_width.max(26.));
        let label = ui.add_sized(
            vec2(width, 0.),
            egui::Label::new(RichText::new(value).size(13.).monospace())
                .selectable(true)
                .wrap(),
        );
        let (slot, response) = ui.allocate_exact_size(vec2(copy_width, 25.), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, description));
        let color = if response.hovered() || response.has_focus() {
            theme.teal
        } else {
            theme.quiet
        };
        let first_line = label.rect.top() + text_size.y / 2.;
        let center = Pos2::new(
            slot.center().x,
            first_line.clamp(slot.top() + 6., slot.bottom() - 6.),
        );
        icon(ui.painter(), center, 13., Icon::Copy, color);
        if response.on_hover_text(description).clicked() {
            ui.ctx().copy_text(value.to_owned());
            true
        } else {
            false
        }
    })
    .inner
}

pub fn action(
    ui: &mut Ui,
    theme: Theme,
    label: &str,
    glyph: Option<Icon>,
    primary: bool,
    size: Vec2,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let ink = if enabled && primary {
        theme.action_ink
    } else {
        theme.ink
    };
    let text = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(13., FontFamily::Name("heading".into())),
        ink,
    );
    let icon_size = 18.;
    let reserved = if glyph.is_some() { icon_size + 7. } else { 0. };
    let content_width = text.size().x + reserved;
    let (rect, response) = ui.allocate_exact_size(
        vec2(size.x.max(content_width + 23.), size.y.max(32.)),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let color = if !enabled {
        theme.canvas
    } else if primary {
        theme.action
    } else {
        theme.fill
    };
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, enabled && response.hovered(), 0.12);
    let highlight = if primary {
        color.lerp_to_gamma(theme.ink, 0.22)
    } else {
        theme.hover_fill(color)
    };
    let intensity = if enabled && response.is_pointer_button_down_on() {
        1.
    } else {
        hover
    };
    ui.painter().rect_filled(
        rect,
        CONTROL_RADIUS,
        color.lerp_to_gamma(highlight, intensity),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CONTROL_RADIUS,
            Stroke::new(2., theme.teal),
            StrokeKind::Inside,
        );
    }
    if let Some(glyph) = glyph {
        icon(
            ui.painter(),
            rect.center() + vec2((icon_size - content_width) / 2., 0.),
            icon_size,
            glyph,
            ink,
        );
    }
    ui.painter().galley(
        rect.center() + vec2(-content_width / 2. + reserved, -text.size().y / 2.),
        text,
        ink,
    );
    response
}

pub fn dialog<T>(
    ctx: &egui::Context,
    theme: Theme,
    id: &'static str,
    width: f32,
    body: impl FnOnce(&mut Ui) -> T,
) -> egui::ModalResponse<T> {
    let id = egui::Id::unique(id);
    let width = width.min(ctx.content_rect().width() - 68.).max(220.);
    let height = (ctx.content_rect().height() - 94.).max(180.);
    egui::Modal::new(id)
        .backdrop_color(egui::Color32::from_black_alpha(if theme.dark {
            145
        } else {
            95
        }))
        .area(egui::Modal::default_area(id).default_size(vec2(width + 40., height + 40.)))
        .frame(
            egui::Frame::new()
                .fill(theme.paper)
                .stroke(Stroke::new(1., theme.line))
                .corner_radius(CARD_RADIUS)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 9],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(76),
                })
                .inner_margin(19),
        )
        .show(ctx, |ui| {
            theme.apply(ui);
            ui.set_width(width);
            ui.set_max_height(height);
            egui::ScrollArea::vertical()
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| ui.vertical_centered(body).inner)
                .inner
        })
}

pub fn appearance(
    ui: &mut Ui,
    theme: Theme,
    current: egui::ThemePreference,
) -> Option<egui::ThemePreference> {
    use egui::ThemePreference::{Dark, Light, System};
    let mut selected = None;
    card(ui, theme, 12, |ui| {
        let wide = ui.available_width() >= 500.;
        let mut choices = |ui: &mut Ui| {
            for (label, preference) in [("System", System), ("Light", Light), ("Dark", Dark)] {
                if action(
                    ui,
                    theme,
                    label,
                    None,
                    current == preference,
                    vec2(94., 34.),
                )
                .clicked()
                {
                    selected = Some(preference);
                }
            }
        };
        if wide {
            ui.horizontal(|ui| {
                ui.label(heading("Appearance", 15., theme.ink));
                ui.add_space(
                    (ui.available_width() - 282. - 2. * ui.spacing().item_spacing.x).max(0.),
                );
                choices(ui);
            });
        } else {
            ui.label(heading("Appearance", 15., theme.ink));
            control_row(ui, choices);
        }
    });
    selected
}

pub fn slider<T: egui::emath::Numeric>(
    ui: &mut Ui,
    theme: Theme,
    label: &str,
    value: &mut T,
    range: RangeInclusive<T>,
) -> egui::Response {
    ui.scope(|ui| {
        ui.label(heading(label, 13., theme.ink));
        let rail = (ui.available_width() - 76.).clamp(70., 290.);
        ui.spacing_mut().slider_width = rail;
        ui.visuals_mut().widgets.inactive.bg_fill = theme.line;
        ui.visuals_mut().widgets.inactive.fg_stroke.color = theme.teal;
        ui.visuals_mut().widgets.hovered.fg_stroke.color = theme.teal;
        ui.visuals_mut().widgets.active.fg_stroke.color = theme.teal;
        ui.add(
            egui::Slider::new(value, range)
                .handle_shape(egui::style::HandleShape::Circle)
                .trailing_fill(true),
        )
        .on_hover_text(label)
    })
    .inner
}

pub fn toggle(ui: &mut Ui, theme: Theme, value: &mut bool, label: &str) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 34.), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *value, label)
    });
    let square = Rect::from_center_size(
        egui::pos2(rect.left() + 13., rect.center().y),
        vec2(17., 17.),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CONTROL_RADIUS, theme.hover_fill(theme.paper));
    }
    let color = if *value {
        theme.teal
    } else if response.hovered() {
        theme.selected
    } else {
        theme.canvas
    };
    let border = if response.hovered() || response.has_focus() || *value {
        theme.teal
    } else {
        theme.line
    };
    ui.painter().rect(
        square,
        4,
        color,
        Stroke::new(1., border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        egui::pos2(square.right() + 10., rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        theme.ink,
    );
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    #[test]
    fn hovering_changes_primary_and_secondary_button_fill_in_both_themes() {
        for (dark, primary) in [(false, true), (false, false), (true, true), (true, false)] {
            let theme = Theme::new(dark);
            let ctx = egui::Context::default();
            fonts(&ctx);
            let bounds = std::cell::Cell::new(Rect::NOTHING);
            let fill = |time, events| {
                let output = crate::headless_frame(
                    &ctx,
                    egui::RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        theme.apply(ui);
                        bounds.set(
                            action(ui, theme, "Test button", None, primary, vec2(130., 42.)).rect,
                        );
                    },
                );
                output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Rect(rect) if rect.rect == bounds.get() => Some(rect.fill),
                        _ => None,
                    })
                    .expect("control fill")
            };
            let idle = fill(1., vec![]);
            let pointer = bounds.get().center();
            let _ = fill(1.05, vec![egui::Event::PointerMoved(pointer)]);
            let _ = fill(1.15, vec![]);
            let hovered = fill(1.35, vec![]);
            assert_ne!(idle, hovered, "dark={dark}, primary={primary}");
        }
    }
    #[test]
    fn every_icon_has_distinct_visible_ink_at_toolbar_densities() {
        let icons = [
            Icon::Dashboard,
            Icon::Activity,
            Icon::Wallet,
            Icon::Network,
            Icon::NetworkOff,
            Icon::Lightning,
            Icon::LightningOff,
            Icon::Cpu,
            Icon::Folder,
            Icon::Settings,
            Icon::Send,
            Icon::Receive,
            Icon::Reward,
            Icon::Scan,
            Icon::Eye,
            Icon::EyeOff,
            Icon::Lock,
            Icon::LockOpen,
            Icon::Backup,
            Icon::More,
            Icon::Trash,
            Icon::Copy,
            Icon::Plus,
            Icon::Download,
            Icon::Upload,
        ];
        let ctx = egui::Context::default();
        fonts(&ctx);
        for density in [1., 1.25, 1.5, 2.] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let _ = crate::headless_frame(&ctx, input, |ui| {
                for extent in [16., 18., 21.] {
                    let mut glyphs = std::collections::BTreeSet::new();
                    for glyph in icons {
                        let galley = icon_layout(ui.painter(), extent, glyph, Color32::WHITE);
                        assert_eq!(galley.pixels_per_point, density);
                        let bounds = galley.mesh_bounds;
                        let size = bounds.size();
                        assert!(bounds.is_finite());
                        assert!(size.x > 0. && size.y > 0.);
                        assert!(size.x <= extent + 2. && size.y <= extent + 2.);
                        let raster = galley.rows[0].glyphs[0].uv_rect;
                        assert!(!raster.is_nothing());
                        assert!(glyphs.insert((raster.min, raster.max)));
                    }
                }
            });
        }
    }
}
