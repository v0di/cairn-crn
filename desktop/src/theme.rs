use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, FontData, FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect,
    Response, RichText, Shape, Stroke, StrokeKind, TextStyle, Ui, pos2, vec2,
};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub canvas: Color32,
    pub surface: Color32,
    pub inset: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub purple: Color32,
    pub primary: Color32,
    pub primary_hover: Color32,
    pub soft: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub green_soft: Color32,
    pub amber: Color32,
    pub amber_soft: Color32,
    pub error: Color32,
    pub error_soft: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                canvas: rgb(0x0b1625),
                surface: rgb(0x122339),
                inset: rgb(0x0d1b2d),
                line: rgb(0x314964),
                text: rgb(0xf1f7ff),
                muted: rgb(0xb4c9e1),
                purple: rgb(0x86c6ff),
                primary: rgb(0x245bbb),
                primary_hover: rgb(0x2856a4),
                soft: rgb(0x1b3656),
                blue: rgb(0x90ccff),
                green: rgb(0x75e0bc),
                green_soft: rgb(0x1a3836),
                amber: rgb(0xffd48c),
                amber_soft: rgb(0x3e3024),
                error: rgb(0xffaabd),
                error_soft: rgb(0x422a3b),
            }
        } else {
            Self {
                dark,
                canvas: rgb(0xeaf2fa),
                surface: rgb(0xfbfdff),
                inset: rgb(0xf3f8fe),
                line: rgb(0xc7d9eb),
                text: rgb(0x0c2942),
                muted: rgb(0x455e77),
                purple: rgb(0x154989),
                primary: rgb(0x194aa7),
                primary_hover: rgb(0x123978),
                soft: rgb(0xdfedfd),
                blue: rgb(0x1e5899),
                green: rgb(0x126853),
                green_soft: rgb(0xe4f5ed),
                amber: rgb(0x805014),
                amber_soft: rgb(0xfff2da),
                error: rgb(0xa12d4b),
                error_soft: rgb(0xffedf2),
            }
        }
    }

    pub fn apply(self, ui: &mut Ui) {
        let style = ui.style_mut();
        style.spacing.item_spacing = vec2(9.0, 8.0);
        style.spacing.interact_size.y = 34.0;
        style.spacing.button_padding = vec2(13.0, 6.0);
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.0));
        style.text_styles.insert(TextStyle::Button, semibold(15.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.0));
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = self.canvas;
        visuals.window_fill = self.surface;
        visuals.window_corner_radius = 0.into();
        visuals.menu_corner_radius = 0.into();
        visuals.extreme_bg_color = self.inset;
        visuals.faint_bg_color = self.inset;
        visuals.hyperlink_color = self.purple;
        visuals.override_text_color = Some(self.text);
        visuals.selection.bg_fill = self.primary;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        let widgets = &mut visuals.widgets;
        widgets.inactive.bg_fill = self.surface;
        widgets.inactive.weak_bg_fill = self.surface;
        widgets.inactive.bg_stroke = Stroke::new(1.0, self.line);
        widgets.hovered.bg_fill = self.soft;
        widgets.hovered.weak_bg_fill = self.soft;
        widgets.hovered.bg_stroke = Stroke::new(1.0, self.purple);
        widgets.active.bg_fill = self.soft;
        widgets.active.weak_bg_fill = self.soft;
        widgets.active.bg_stroke = Stroke::new(1.0, self.purple);
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            state.corner_radius = 0.into();
            state.expansion = 0.0;
            state.fg_stroke.color = self.text;
        }
        widgets.noninteractive.corner_radius = 0.into();
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        widgets.noninteractive.fg_stroke.color = self.muted;
        style.visuals = visuals;
    }

    pub fn panel(self) -> Frame {
        Frame::new()
            .fill(self.surface)
            .stroke(Stroke::new(1.0, self.line))
            .inner_margin(Margin::same(16))
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (id, bytes) in [
        (
            "Source Sans 3",
            &include_bytes!("../assets/SourceSans3-Regular.ttf")[..],
        ),
        (
            "Source Sans 3 Semibold",
            &include_bytes!("../assets/SourceSans3-Semibold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(id.into(), Arc::new(FontData::from_static(bytes)));
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "Source Sans 3".into());
    let mut bold = proportional.clone();
    bold.insert(0, "Source Sans 3 Semibold".into());
    fonts.families.insert(bold_family(), bold);
    ctx.set_fonts(fonts);
    for (key, bytes) in [
        (
            "mountain-light",
            include_bytes!("../assets/cairn-mountain.rgba"),
        ),
        (
            "mountain-dark",
            include_bytes!("../assets/cairn-mountain-night.rgba"),
        ),
    ] {
        let image = egui::ColorImage::from_rgba_unmultiplied([160, 90], bytes);
        let texture = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(key), texture));
    }
}

fn bold_family() -> FontFamily {
    FontFamily::Name("Cairn semibold".into())
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(semibold(size))
}

pub fn caption(ui: &mut Ui, t: Theme, text: impl Into<String>) {
    ui.label(RichText::new(text).size(14.0).color(t.muted));
}

pub fn card<R>(ui: &mut Ui, t: Theme, body: impl FnOnce(&mut Ui) -> R) -> R {
    framed(ui, t.panel(), body).inner
}

pub fn accent_card(ui: &mut Ui, t: Theme, ink: Color32, fill: Color32, body: impl FnOnce(&mut Ui)) {
    let rect = framed(ui, t.panel().fill(fill), body).response.rect;
    let bar = Rect::from_min_size(
        rect.left_top() + vec2(1.0, 1.0),
        vec2(3.0, rect.height() - 2.0),
    );
    ui.painter().rect_filled(bar, 0, ink);
}

fn framed<R>(ui: &mut Ui, frame: Frame, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let width = ui.available_width() - frame.total_margin().sum().x;
    frame.show(ui, |ui| {
        ui.set_width(width.max(0.0));
        body(ui)
    })
}

pub fn column(ui: &mut Ui, width: f32, body: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            body(ui);
        },
    );
}

pub fn action(ui: &mut Ui, t: Theme, label: &str, primary: bool) -> Response {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.spacing.interact_size.y = 37.0;
        let text = if primary {
            let widgets = &mut style.visuals.widgets;
            for (state, color) in [
                (&mut widgets.inactive, t.primary),
                (&mut widgets.hovered, t.primary_hover),
                (&mut widgets.active, t.primary_hover),
            ] {
                state.weak_bg_fill = color;
                state.bg_fill = color;
                state.bg_stroke = Stroke::new(1.0, color);
            }
            title(label, 15.0).color(Color32::WHITE)
        } else {
            title(label, 15.0).color(t.purple)
        };
        ui.add(egui::Button::new(text).corner_radius(0))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

pub fn field(
    ui: &mut Ui,
    id: &'static str,
    label: &str,
    value: &mut String,
    hint: &str,
) -> Response {
    ui.push_id(id, |ui| {
        let label = ui.label(title(label, 15.0));
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, 35.0)),
        )
        .labelled_by(label.id)
    })
    .inner
}

pub fn readonly(ui: &mut Ui, value: &str) {
    let mut value = value;
    ui.add(
        egui::TextEdit::multiline(&mut value)
            .font(TextStyle::Monospace)
            .desired_rows(1)
            .desired_width(f32::INFINITY),
    );
}

#[derive(Clone, Copy)]
pub enum Icon {
    Overview,
    Activity,
    Send,
    Receive,
    Wallet,
    Node,
    Shield,
    Phone,
    Refresh,
    Eye,
    EyeOff,
    Sun,
    Moon,
    Reward,
    Check,
    Notice,
}

pub fn draw_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let p = |x, y| center + vec2(x - 12.0, y - 12.0) * (size / 24.0);
    let stroke = Stroke::new(1.6, color);
    let line = |points: &[(f32, f32)]| {
        painter.add(Shape::line(
            points.iter().map(|&(x, y)| p(x, y)).collect(),
            stroke,
        ));
    };
    let rect = |x1, y1, x2, y2| {
        painter.rect_stroke(
            Rect::from_min_max(p(x1, y1), p(x2, y2)),
            2.0,
            stroke,
            StrokeKind::Inside,
        );
    };
    match icon {
        Icon::Check => line(&[(4.0, 12.0), (9.0, 17.0), (20.0, 6.0)]),
        Icon::Notice => {
            painter.circle_stroke(center, 9.0 * size / 24.0, stroke);
            line(&[(12.0, 7.0), (12.0, 12.5)]);
            painter.circle_filled(p(12.0, 16.0), 0.9, color);
        }
        Icon::Overview => {
            for (x, y) in [(3.0, 3.0), (13.5, 3.0), (3.0, 13.5), (13.5, 13.5)] {
                rect(x, y, x + 7.5, y + 7.5);
            }
        }
        Icon::Activity => line(&[
            (2.0, 12.0),
            (7.0, 12.0),
            (10.0, 5.0),
            (14.0, 19.0),
            (17.0, 12.0),
            (22.0, 12.0),
        ]),
        Icon::Send => {
            line(&[(5.0, 19.0), (19.0, 5.0)]);
            line(&[(8.0, 5.0), (19.0, 5.0), (19.0, 16.0)]);
        }
        Icon::Receive => {
            line(&[(19.0, 5.0), (5.0, 19.0)]);
            line(&[(5.0, 8.0), (5.0, 19.0), (16.0, 19.0)]);
        }
        Icon::Wallet => {
            rect(3.0, 6.0, 21.0, 20.0);
            line(&[(4.0, 6.0), (16.0, 3.0), (18.0, 6.0)]);
            line(&[(20.0, 11.0), (14.0, 11.0), (14.0, 15.0), (20.0, 15.0)]);
            painter.circle_filled(p(16.8, 13.0), 1.0, color);
        }
        Icon::Node => {
            rect(3.0, 4.0, 21.0, 16.0);
            line(&[(12.0, 16.0), (12.0, 21.0)]);
            line(&[(7.0, 21.0), (17.0, 21.0)]);
        }
        Icon::Shield => {
            line(&[
                (12.0, 3.0),
                (20.0, 6.0),
                (20.0, 13.0),
                (17.0, 18.0),
                (12.0, 21.0),
                (7.0, 18.0),
                (4.0, 13.0),
                (4.0, 6.0),
                (12.0, 3.0),
            ]);
            line(&[(8.0, 12.0), (11.0, 15.0), (16.0, 10.0)]);
        }
        Icon::Phone => {
            rect(6.0, 2.0, 18.0, 22.0);
            line(&[(10.0, 18.0), (14.0, 18.0)]);
        }
        Icon::Refresh => {
            line(&[
                (20.0, 9.0),
                (17.0, 5.0),
                (12.0, 4.0),
                (7.0, 6.0),
                (4.0, 11.0),
                (5.0, 16.0),
                (9.0, 20.0),
                (15.0, 20.0),
                (19.0, 17.0),
            ]);
            line(&[(20.0, 4.0), (20.0, 9.0), (15.0, 9.0)]);
        }
        Icon::Eye | Icon::EyeOff => {
            line(&[
                (2.0, 12.0),
                (6.0, 8.0),
                (12.0, 6.0),
                (18.0, 8.0),
                (22.0, 12.0),
                (18.0, 16.0),
                (12.0, 18.0),
                (6.0, 16.0),
                (2.0, 12.0),
            ]);
            painter.circle_stroke(p(12.0, 12.0), size / 8.0, stroke);
            if matches!(icon, Icon::EyeOff) {
                line(&[(3.0, 21.0), (21.0, 3.0)]);
            }
        }
        Icon::Sun => {
            painter.circle_stroke(center, size / 4.5, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let direction = vec2(a.cos(), a.sin());
                painter.line_segment(
                    [
                        center + direction * size * 0.34,
                        center + direction * size * 0.47,
                    ],
                    stroke,
                );
            }
        }
        Icon::Moon => {
            let curves = [
                [(11.0, 3.2), (5.3, 3.9), (2.7, 8.2), (3.2, 13.5)],
                [(3.2, 13.5), (3.8, 20.3), (13.4, 24.2), (18.9, 17.9)],
                [(18.9, 17.9), (20.3, 16.3), (20.8, 14.7), (21.0, 12.9)],
                [(21.0, 12.9), (14.6, 16.5), (7.3, 10.2), (11.0, 3.2)],
            ];
            for curve in curves {
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    curve.map(|(x, y)| p(x, y)),
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
        Icon::Reward => {
            line(&[
                (12.0, 3.0),
                (20.0, 8.0),
                (20.0, 16.0),
                (12.0, 21.0),
                (4.0, 16.0),
                (4.0, 8.0),
                (12.0, 3.0),
            ]);
            line(&[(4.0, 8.0), (12.0, 13.0), (20.0, 8.0)]);
            line(&[(12.0, 13.0), (12.0, 21.0)]);
        }
    }
}

pub fn badge(ui: &mut Ui, icon: Icon, background: Color32, foreground: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0, background);
    draw_icon(ui.painter(), r.center(), 19.0, icon, foreground);
}

pub fn control(ui: &mut Ui, t: Theme, icon: Icon, label: &str) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, ui.is_enabled(), label)
    });
    let fill = if response.hovered() {
        t.soft
    } else {
        t.surface
    };
    let border = if response.has_focus() {
        t.purple
    } else {
        t.line
    };
    ui.painter()
        .rect(r, 0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let ink = if ui.is_enabled() { t.text } else { t.muted };
    draw_icon(ui.painter(), r.center(), 18.0, icon, ink);
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn wallet_control(ui: &mut Ui, t: Theme, detail: Option<&str>) -> Response {
    let size = if detail.is_some() {
        vec2(184.0, 46.0)
    } else {
        vec2(128.0, 40.0)
    };
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::Button,
            ui.is_enabled(),
            "Your wallet",
        )
    });
    let stroke = if response.has_focus() {
        t.purple
    } else {
        t.line
    };
    let bg = if response.hovered() {
        t.soft
    } else {
        t.surface
    };
    let painter = ui.painter();
    painter.rect(rect, 0, bg, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let center_y = rect.center().y;
    let badge_center = pos2(rect.left() + 22.0, center_y);
    painter.rect_filled(
        Rect::from_center_size(badge_center, vec2(28.0, 28.0)),
        0,
        t.soft,
    );
    let ink = if ui.is_enabled() { t.text } else { t.muted };
    draw_icon(painter, badge_center, 17.0, Icon::Wallet, t.purple);
    let x = rect.left() + 42.0;
    let y = if detail.is_some() {
        center_y - 8.0
    } else {
        center_y
    };
    painter.text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        "Your wallet",
        semibold(15.0),
        ink,
    );
    if let Some(detail) = detail {
        painter.text(
            pos2(x, center_y + 9.0),
            Align2::LEFT_CENTER,
            detail,
            FontId::proportional(12.0),
            t.muted,
        );
    }
    let chevron = rect.right() - 12.0;
    painter.add(Shape::line(
        vec![
            pos2(chevron - 3.5, center_y - 1.5),
            pos2(chevron, center_y + 2.0),
            pos2(chevron + 3.5, center_y - 1.5),
        ],
        Stroke::new(1.4, t.muted),
    ));
    response
        .on_hover_text("Choose a wallet")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn shortcut(ui: &mut Ui, t: Theme, icon: Icon, label: &str, featured: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 99.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, ui.is_enabled(), label)
    });
    let palette = if featured {
        if t.dark {
            (rgb(0x3a2b27), rgb(0xffc494))
        } else {
            (rgb(0xffe9d8), rgb(0x813d10))
        }
    } else if response.hovered() {
        (t.soft, t.purple)
    } else {
        (t.surface, t.purple)
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        12,
        palette.0,
        Stroke::new(
            1.0,
            if response.has_focus() || response.hovered() {
                palette.1
            } else {
                t.line
            },
        ),
        StrokeKind::Inside,
    );
    let center = pos2(rect.center().x, rect.top() + 35.0);
    painter.circle_filled(
        center,
        20.0,
        if featured {
            palette.1.gamma_multiply(0.14)
        } else {
            t.soft
        },
    );
    draw_icon(painter, center, 21.0, icon, palette.1);
    painter.text(
        pos2(rect.center().x, rect.top() + 72.0),
        Align2::CENTER_CENTER,
        label,
        semibold(15.0),
        palette.1,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn sidebar_item(
    ui: &mut Ui,
    t: Theme,
    icon: Icon,
    label: &str,
    compact: bool,
    selected: bool,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 42.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::accesskit::Role::Button,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    let painter = ui.painter();
    if selected || response.hovered() {
        painter.rect_filled(rect, 8, t.soft);
    }
    if response.has_focus() {
        painter.rect_stroke(rect, 8, Stroke::new(1.0, t.purple), StrokeKind::Inside);
    }
    let ink = if selected { t.purple } else { t.muted };
    let x = if compact {
        rect.center().x
    } else {
        rect.left() + 20.0
    };
    draw_icon(painter, pos2(x, rect.center().y), 20.0, icon, ink);
    if !compact {
        painter.text(
            pos2(rect.left() + 41.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            semibold(15.0),
            ink,
        );
    }
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn brand(ui: &mut Ui, t: Theme) {
    ui.horizontal_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(51.0, 29.0), egui::Sense::hover());
        let id = egui::Id::unique(if t.dark {
            "mountain-dark"
        } else {
            "mountain-light"
        });
        if let Some(texture) = ui
            .ctx()
            .data_mut(|data| data.get_temp::<egui::TextureHandle>(id))
        {
            ui.painter().image(
                texture.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        ui.label(title("Cairn", 27.0).color(t.text));
    });
}

pub fn portfolio_theme(mut t: Theme) -> Theme {
    if t.dark {
        t.surface = rgb(0x103461);
        t.line = rgb(0x476f97);
        t.text = rgb(0xf4faff);
        t.muted = rgb(0xbfddfc);
        t.purple = rgb(0x74c8ff);
        t.soft = rgb(0x224a73);
        t.green = rgb(0x9af2d5);
    } else {
        t.surface = rgb(0xe1f0fc);
        t.line = rgb(0xaacce8);
        t.text = rgb(0x0c2942);
        t.muted = rgb(0x345d83);
        t.purple = rgb(0x1c65a7);
        t.soft = rgb(0xcfebff);
        t.green = rgb(0x126853);
    }
    t.inset = t.surface;
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portfolio_palette_tracks_the_selected_theme() {
        let light = portfolio_theme(Theme::new(false));
        let dark = portfolio_theme(Theme::new(true));
        assert!(!light.dark);
        assert!(dark.dark);
        assert_ne!(light.surface, dark.surface);
        assert_ne!(light.line, dark.line);
        assert_ne!(light.text, dark.text);
        assert_ne!(light.green, dark.green);
    }
}
