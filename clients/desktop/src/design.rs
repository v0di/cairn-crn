use eframe::egui::{
    self, Color32, FontId, Frame, Margin, Rect, RichText, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

#[derive(Clone, Copy)]
pub struct Skin {
    pub paper: Color32,
    pub raised: Color32,
    pub recessed: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub highlight: Color32,
    pub action: Color32,
    pub action_text: Color32,
    pub warning: Color32,
    pub bad: Color32,
    pub vault: Color32,
    pub dark: bool,
}

const fn color(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Skin {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                paper: color(0x141917),
                raised: color(0x202823),
                recessed: color(0x19211d),
                line: color(0x3b4941),
                ink: color(0xf1f5ee),
                muted: color(0xb4c2b7),
                accent: color(0x9bd8bf),
                highlight: color(0x294337),
                action: color(0x9bd8bf),
                action_text: color(0x092d22),
                warning: color(0xf4cb86),
                bad: color(0xffadac),
                vault: color(0x23372e),
                dark,
            }
        } else {
            Self {
                paper: color(0xf2efe8),
                raised: color(0xfffdfa),
                recessed: color(0xf3f4ed),
                line: color(0xd2d8cd),
                ink: color(0x232c27),
                muted: color(0x4f5e55),
                accent: color(0x175849),
                highlight: color(0xe5efe5),
                action: color(0x175849),
                action_text: color(0xffffff),
                warning: color(0x765011),
                bad: color(0x9c342e),
                vault: color(0xe2ede4),
                dark,
            }
        }
    }

    pub fn apply(self, ui: &mut Ui) {
        let style = ui.style_mut();
        style.spacing.item_spacing = vec2(9.0, 8.0);
        style.spacing.interact_size.y = 35.0;
        style.spacing.button_padding = vec2(12.0, 7.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(15.0));
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.override_text_color = Some(self.ink);
        visuals.panel_fill = self.paper;
        visuals.window_fill = self.raised;
        visuals.extreme_bg_color = self.recessed;
        visuals.faint_bg_color = self.recessed;
        visuals.window_corner_radius = 10.into();
        visuals.menu_corner_radius = 8.into();
        visuals.selection.bg_fill = self.highlight;
        visuals.selection.stroke = Stroke::new(1.0, self.accent);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.bg_fill = self.raised;
            widget.weak_bg_fill = self.raised;
            widget.bg_stroke = Stroke::new(1.0, self.line);
            widget.fg_stroke = Stroke::new(1.0, self.ink);
            widget.corner_radius = 7.into();
            widget.expansion = 0.0;
        }
        visuals.widgets.hovered.bg_fill = self.highlight;
        visuals.widgets.hovered.weak_bg_fill = self.highlight;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5, self.accent);
        visuals.widgets.open.bg_stroke = Stroke::new(1.5, self.accent);
        style.visuals = visuals;
    }

    pub fn panel(self) -> Frame {
        Frame::new()
            .fill(self.raised)
            .stroke(Stroke::new(1.0, self.line))
            .corner_radius(10)
            .inner_margin(Margin::same(17))
    }
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).strong()
}

pub fn hint(ui: &mut Ui, skin: Skin, value: impl Into<String>) {
    ui.label(RichText::new(value).color(skin.muted).size(14.0));
}

pub fn card<R>(ui: &mut Ui, skin: Skin, paint: impl FnOnce(&mut Ui) -> R) -> R {
    let width = (ui.available_width() - skin.panel().total_margin().sum().x).max(0.0);
    skin.panel()
        .show(ui, |ui| {
            ui.set_width(width);
            paint(ui)
        })
        .inner
}

#[derive(Clone, Copy)]
pub enum Action {
    Primary,
    Secondary,
    Quiet,
    Destructive,
}

pub fn button(ui: &mut Ui, skin: Skin, label: &str, kind: Action) -> egui::Response {
    let (fill, ink, stroke) = match kind {
        Action::Primary => (skin.action, skin.action_text, Stroke::NONE),
        Action::Secondary => (skin.raised, skin.accent, Stroke::new(1.0, skin.line)),
        Action::Quiet => (Color32::TRANSPARENT, skin.accent, Stroke::NONE),
        Action::Destructive => (skin.raised, skin.bad, Stroke::new(1.0, skin.line)),
    };
    let desired = egui::Button::new(title(label, 15.0).color(ink))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(8)
        .min_size(vec2(0.0, 37.0));
    ui.add(desired)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn entry(ui: &mut Ui, label: &str, hint: &str, value: &mut String) -> egui::Response {
    let title = ui.label(title(label, 15.0));
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .min_size(vec2(0.0, 37.0)),
    )
    .labelled_by(title.id)
}

pub fn password(ui: &mut Ui, skin: Skin, value: &mut String, visible: &mut bool) -> egui::Response {
    let label = ui.label(title("Wallet password", 15.0));
    ui.horizontal(|ui| {
        let field = ui
            .add(
                egui::TextEdit::singleline(value)
                    .password(!*visible)
                    .min_size(vec2(0.0, 37.0))
                    .desired_width((ui.available_width() - 83.0).max(110.0)),
            )
            .labelled_by(label.id);
        if button(
            ui,
            skin,
            if *visible { "Hide" } else { "Show" },
            Action::Secondary,
        )
        .clicked()
        {
            *visible = !*visible;
            field.request_focus();
        }
        field
    })
    .inner
}

pub fn data_label(ui: &mut Ui, skin: Skin, caption: &str, value: &str) {
    ui.label(title(caption, 14.0).color(skin.muted));
    let mut readonly = value;
    ui.add(
        egui::TextEdit::multiline(&mut readonly)
            .interactive(false)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY)
            .desired_rows(1),
    );
}

pub fn brand(ui: &mut Ui, skin: Skin) {
    ui.horizontal_centered(|ui| {
        let (bounds, _) = ui.allocate_exact_size(vec2(29.0, 29.0), egui::Sense::hover());
        let pen = ui.painter();
        pen.rect_filled(bounds, 6, skin.accent);
        let p = bounds.min;
        let ink = skin.action_text;
        pen.add(Shape::line(
            vec![
                p + vec2(21.0, 8.0),
                p + vec2(12.0, 8.0),
                p + vec2(8.0, 12.0),
                p + vec2(8.0, 18.0),
                p + vec2(12.0, 22.0),
                p + vec2(21.0, 22.0),
            ],
            Stroke::new(2.1, ink),
        ));
        pen.line_segment(
            [p + vec2(14.0, 15.0), p + vec2(21.0, 15.0)],
            Stroke::new(1.7, ink),
        );
        ui.label(title("CAIRN", 20.0));
    });
}

pub fn nav(ui: &mut Ui, skin: Skin, icon: &str, text: &str, small: bool, chosen: bool) -> bool {
    let label = if small {
        icon.into()
    } else {
        format!("{icon}   {text}")
    };
    let rich =
        egui::Button::new(title(label, 15.0).color(if chosen { skin.accent } else { skin.muted }))
            .fill(if chosen {
                skin.highlight
            } else {
                Color32::TRANSPARENT
            })
            .stroke(if chosen {
                Stroke::new(1.0, skin.line)
            } else {
                Stroke::NONE
            })
            .corner_radius(8)
            .min_size(vec2(ui.available_width(), 36.0))
            .sense(egui::Sense::click());
    let response = ui.add(rich).on_hover_text(text);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, ui.is_enabled(), chosen, text)
    });
    response.clicked()
}

pub fn balance(ui: &mut Ui, skin: Skin, amount: &str, large: bool) {
    let size = if large && ui.available_width() > 420.0 {
        48.0
    } else if large {
        32.0
    } else {
        14.0
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(amount)
                .monospace()
                .size(size)
                .strong()
                .color(skin.ink),
        );
        ui.label(title("CRN", if large { 15.0 } else { 12.0 }).color(skin.muted));
    });
}

pub fn vault(ui: &mut Ui, skin: Skin, phase: f32, opening: bool) {
    let width = ui.available_width().min(235.0);
    let height = width * 0.56;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let painter = ui.painter();
    let s = width / 235.0;
    let place = |x: f32, y: f32| rect.left_top() + vec2(x, y) * s;
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let turn = ease((phase - 0.42) / 0.27);
    let release = ease((phase - 0.63) / 0.34);
    let latch = ease(phase / 0.42);
    let raised = if opening { release } else { 1.0 - latch };
    painter.rect_filled(rect, 13, skin.vault);
    let (sin, cos) = (raised * 0.28).sin_cos();
    let rotate = |x: f32, y: f32| {
        let pivot = pos2(128.0, 69.0);
        let offset = pos2(x, y) - pivot;
        place(
            pivot.x + offset.x * cos - offset.y * sin,
            pivot.y + offset.x * sin + offset.y * cos,
        )
    };
    let metal = Stroke::new(8.0 * s, skin.accent);
    painter.line_segment([rotate(128., 70.), rotate(128., 48.)], metal);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [
            rotate(128., 48.),
            rotate(128., 14.),
            rotate(76., 14.),
            rotate(76., 48.),
        ],
        false,
        Color32::TRANSPARENT,
        metal,
    ));
    painter.line_segment([rotate(76., 48.), rotate(76., 67.)], metal);
    let body = Rect::from_min_max(place(60., 64.), place(144., 111.));
    painter.rect(
        body,
        9,
        skin.accent,
        Stroke::new(1.0, skin.line),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [place(69., 70.), place(135., 70.)],
        Stroke::new(1.0, skin.action_text.gamma_multiply(0.27)),
    );
    painter.circle_filled(place(102., 84.), 5.2 * s, skin.action_text);
    painter.line_segment(
        [place(102., 87.), place(102., 96.)],
        Stroke::new(4.0 * s, skin.action_text),
    );
    let insertion = if opening {
        ease((phase - 0.04) / 0.37)
    } else {
        1.0 - ease((phase - 0.64) / 0.35)
    };
    if insertion > 0.0 && (phase < 0.995 || !opening) {
        let angle = (if opening { turn } else { 1.0 - turn }) * -0.55;
        let (sin, cos) = angle.sin_cos();
        let tip = 154.0 - 52.0 * insertion;
        let key = |x: f32, y: f32| place(tip + x * cos - y * sin, 85. + x * sin + y * cos);
        let key_ink = if skin.dark {
            color(0xffdcaa)
        } else {
            color(0x8d5928)
        };
        let edge = Stroke::new(5.0 * s, key_ink);
        painter.circle_stroke(key(46., 0.), 11.0 * s, edge);
        painter.line_segment([key(0., 0.), key(36., 0.)], edge);
        painter.line_segment([key(5., 0.), key(5., 7.)], edge);
        painter.line_segment([key(16., 0.), key(16., 5.)], edge);
    }
}

pub fn qr(ui: &mut Ui, raw: &str) {
    let Ok(code) = qrcode::QrCode::new(raw.as_bytes()) else {
        return;
    };
    let unit = (ui.available_width().min(262.) / (code.width() + 8) as f32).floor();
    if unit < 1.0 {
        return;
    }
    let size = unit * (code.width() + 8) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0, Color32::WHITE);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == qrcode::Color::Dark {
                let origin = rect.min + vec2((x + 4) as f32 * unit, (y + 4) as f32 * unit);
                ui.painter().rect_filled(
                    Rect::from_min_size(origin, vec2(unit, unit)),
                    0,
                    Color32::BLACK,
                );
            }
        }
    }
}

pub fn dialog_heading(ui: &mut Ui, title_text: &str) {
    ui.label(title(title_text, 26.0));
}
