use eframe::egui::{
    self, Color32, FontData, FontFamily, FontId, Margin, Pos2, Rect, RichText, Stroke, StrokeKind,
    Ui, Vec2, vec2,
};
use std::sync::Arc;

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
                0x1c1b25, 0x262431, 0x312e3f, 0xf4eff9, 0xc1b9d1, 0x484358, 0xb9e4d4, 0xb9e4d4,
                0x192e28, 0x35463f, 0xa4dbb5, 0xf2d39c, 0xffb4c0, 0x35314b,
            ]
        } else {
            [
                0xf5f2f8, 0xfffcff, 0xefebf5, 0x29253b, 0x595169, 0xdcd5e8, 0x2e6c60, 0xcbe8dd,
                0x1b3c33, 0xe0eee8, 0x267049, 0x805719, 0xa33e55, 0xe8e2f5,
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

    pub fn apply(self, ui: &mut Ui) {
        let style = ui.style_mut();
        style.spacing.item_spacing = vec2(7., 6.);
        style.spacing.interact_size.y = 36.;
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
            widget.corner_radius = 0.into();
        }
        visual.widgets.hovered.weak_bg_fill = self.fill;
        visual.widgets.hovered.bg_stroke = Stroke::new(1., self.teal);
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
    ctx.set_fonts(fonts);
}

pub fn heading(text: impl Into<String>, size: f32, ink: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Name("heading".into())))
        .color(ink)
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
        .corner_radius(0)
        .inner_margin(Margin::same(padding.min(17)))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

#[derive(Clone, Copy)]
pub enum Icon {
    Dashboard,
    Activity,
    Wallet,
    Network,
    Settings,
    Send,
    Receive,
    Scan,
    Eye,
    EyeOff,
    Lock,
    Arrow,
    Copy,
    Back,
    Plus,
}

pub fn icon(p: &egui::Painter, center: Pos2, extent: f32, glyph: Icon, color: Color32) {
    let extent = if matches!(glyph, Icon::Wallet) {
        20.
    } else {
        extent
    };
    let at = |x: f32, y: f32| center + vec2(x - 12., y - 12.) * extent / 24.;
    let rect = |x, y, a, b| {
        p.rect_filled(Rect::from_min_max(at(x, y), at(a, b)), 0, color);
    };
    let circle = |x, y, radius| {
        p.circle_filled(at(x, y), radius * extent / 24., color);
    };
    let poly = |points: &[(f32, f32)]| {
        p.add(egui::Shape::convex_polygon(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    let bar = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment(
            [at(a.0, a.1), at(b.0, b.1)],
            Stroke::new(3.2 * extent / 24., color),
        );
    };
    match glyph {
        Icon::Dashboard => {
            for y in [3., 14.] {
                for x in [3., 14.] {
                    rect(x, y, x + 7., y + 7.);
                }
            }
        }
        Icon::Activity => {
            rect(4., 3., 20., 7.);
            rect(4., 7., 7., 9.);
            rect(17., 7., 20., 9.);
            rect(4., 9., 20., 12.);
            rect(4., 12., 7., 14.);
            rect(14., 12., 20., 14.);
            rect(4., 14., 20., 18.);
            for x in [4., 8., 12., 16.] {
                poly(&[(x, 18.), (x + 4., 18.), (x + 2., 21.)]);
            }
        }
        Icon::Wallet => {
            rect(4., 4., 18., 7.);
            rect(3., 8., 14., 20.);
            rect(14., 8., 20., 11.);
            rect(14., 17., 20., 20.);
            rect(15., 12., 22., 16.);
        }
        Icon::Network => {
            for y in [3., 10., 17.] {
                rect(3., y, 17., y + 4.);
                rect(19., y, 21., y + 4.);
            }
        }
        Icon::Settings => {
            for (x, y) in [(9., 5.), (15., 12.), (9., 19.)] {
                rect(3., y - 0.9, 21., y + 0.9);
                circle(x, y, 2.8);
            }
        }
        Icon::Send => {
            bar((5., 19.), (17., 7.));
            poly(&[(9., 4.), (20., 4.), (20., 15.)]);
        }
        Icon::Receive => {
            bar((7., 17.), (19., 5.));
            poly(&[(4., 9.), (4., 20.), (15., 20.)]);
        }
        Icon::Scan => {
            for (x, y, dx, dy) in [
                (3., 3., 1., 1.),
                (21., 3., -1., 1.),
                (3., 21., 1., -1.),
                (21., 21., -1., -1.),
            ] {
                bar((x, y), (x + dx * 4., y));
                bar((x, y), (x, y + dy * 4.));
            }
            rect(8., 11., 16., 13.);
        }
        Icon::Eye => {
            const SEGMENTS: u32 = 24;
            let mut contour = egui::Mesh::default();
            for i in 0..SEGMENTS {
                let angle = i as f32 * std::f32::consts::TAU / SEGMENTS as f32;
                let (y, x) = angle.sin_cos();
                contour.colored_vertex(at(12. + 10. * x, 12. + 5.8 * y * y.abs().sqrt()), color);
                contour.colored_vertex(at(12. + 3.1 * x, 12. + 3.1 * y), color);
            }
            for i in 0..SEGMENTS {
                let a = i * 2;
                let b = ((i + 1) % SEGMENTS) * 2;
                contour.add_triangle(a, b, a + 1);
                contour.add_triangle(a + 1, b, b + 1);
            }
            p.add(egui::Shape::mesh(contour));
        }
        Icon::EyeOff => {
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [at(3., 9.), at(8., 16.), at(16., 16.), at(21., 9.)],
                false,
                Color32::TRANSPARENT,
                Stroke::new(2.8 * extent / 24., color),
            ));
        }
        Icon::Lock => {
            rect(5., 10., 19., 21.);
            bar((8., 10.), (8., 5.));
            bar((8., 5.), (16., 5.));
            bar((16., 5.), (16., 10.));
        }
        Icon::Arrow => {
            rect(4., 10., 15., 14.);
            poly(&[(13., 5.), (22., 12.), (13., 19.)]);
        }
        Icon::Back => {
            rect(9., 10., 20., 14.);
            poly(&[(11., 5.), (2., 12.), (11., 19.)]);
        }
        Icon::Copy => {
            rect(3., 3., 16., 6.);
            rect(3., 6., 6., 16.);
            rect(8., 8., 21., 21.);
        }
        Icon::Plus => {
            rect(10., 4., 14., 20.);
            rect(4., 10., 20., 14.);
        }
    }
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
    let reserved = if glyph.is_some() { 24. } else { 0. };
    let content_width = text.size().x + reserved;
    let (rect, response) = ui.allocate_exact_size(
        vec2(size.x.max(content_width + 23.), size.y.max(32.)),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let color = if !enabled {
        theme.fill
    } else if primary {
        theme.action
    } else {
        theme.paper
    };
    let color = if response.is_pointer_button_down_on() {
        color.lerp_to_gamma(theme.teal, 0.26)
    } else {
        color
    };
    ui.painter().rect(
        rect,
        0,
        color,
        Stroke::new(
            1.,
            if enabled && primary {
                theme.action
            } else {
                theme.line
            },
        ),
        StrokeKind::Inside,
    );
    let fade = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.15);
    if fade > 0. || response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            0,
            Stroke::new(
                if response.has_focus() { 2. } else { 1. },
                theme
                    .teal
                    .linear_multiply(if response.has_focus() { 1. } else { fade }),
            ),
            StrokeKind::Inside,
        );
    }
    if let Some(glyph) = glyph {
        icon(
            ui.painter(),
            rect.center() - vec2(content_width / 2. - 8., 0.),
            16.,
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
        .area(egui::Modal::default_area(id).default_size(vec2(width + 48., height + 48.)))
        .frame(
            egui::Frame::new()
                .fill(theme.paper)
                .stroke(Stroke::new(1., theme.line))
                .inner_margin(23),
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
    let color = if *value { theme.teal } else { theme.canvas };
    let border = if response.hovered() || response.has_focus() || *value {
        theme.teal
    } else {
        theme.line
    };
    ui.painter().rect(
        square,
        0,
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
