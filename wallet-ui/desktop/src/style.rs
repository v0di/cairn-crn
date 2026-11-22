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
    pub shade: [Color32; 2],
    pub balance_ink: Color32,
    pub balance_quiet: Color32,
    pub balance_rule: Color32,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        let colors = if dark {
            [
                0x101322, 0x181d30, 0x20263c, 0xf0f3fa, 0xa6b0c7, 0x333d57, 0x76ded0, 0x76ded0,
                0x102d30, 0x203842, 0x8bd8ac, 0xf4cc55, 0xffa6ad, 0x252956, 0x23434f,
            ]
        } else {
            [
                0xf2f4f8, 0xffffff, 0xe9edf4, 0x151a2d, 0x505c73, 0xd7deea, 0x0b6b63, 0x0b6b63,
                0xffffff, 0xe2f1ee, 0x177544, 0xc38b12, 0xa53343, 0xe4ebfa, 0xdbefef,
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
            a,
            b,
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
            shade: [a, b],
            balance_ink: rgb(if dark { 0xf1f5fc } else { 0x172340 }),
            balance_quiet: rgb(if dark { 0xc5d3e8 } else { 0x425571 }),
            balance_rule: rgb(if dark { 0x647391 } else { 0xb1c2d7 }),
        }
    }

    pub fn apply(self, ui: &mut Ui) {
        let style = ui.style_mut();
        style.spacing.item_spacing = vec2(8., 8.);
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
        ] {
            widget.weak_bg_fill = self.paper;
            widget.bg_fill = self.fill;
            widget.bg_stroke = Stroke::new(1., self.line);
            widget.fg_stroke = Stroke::new(1.4, self.ink);
            widget.corner_radius = 7.into();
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
        .corner_radius(12)
        .inner_margin(Margin::same(padding))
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
    Bell,
    Eye,
    EyeOff,
    Lock,
    Chevron,
    Arrow,
    Check,
    Copy,
    Back,
    Plus,
}

pub fn icon(p: &egui::Painter, center: Pos2, extent: f32, glyph: Icon, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x - 12., y - 12.) * extent / 24.;
    let stroke = Stroke::new(1.6 * extent / 24., color);
    let line = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ))
    };
    let circle = |x, y, r| p.circle_stroke(at(x, y), r * extent / 24., stroke);
    let rect = |x, y, a, b| {
        p.rect_stroke(
            Rect::from_min_max(at(x, y), at(a, b)),
            2,
            stroke,
            StrokeKind::Middle,
        )
    };
    match glyph {
        Icon::Dashboard => {
            rect(3., 3., 10., 10.);
            rect(14., 3., 21., 10.);
            rect(3., 14., 10., 21.);
            rect(14., 14., 21., 21.);
        }
        Icon::Activity => {
            rect(4., 3., 20., 21.);
            line(&[(8., 8.), (16., 8.)]);
            line(&[(8., 12.), (16., 12.)]);
            line(&[(8., 16.), (14., 16.)]);
        }
        Icon::Wallet => {
            rect(3., 6., 21., 20.);
            line(&[(5., 6.), (5., 4.), (17., 4.)]);
            rect(14., 10., 21., 16.);
            circle(17., 13., 0.5);
        }
        Icon::Network => {
            line(&[(11., 8.), (7., 15.)]);
            line(&[(13., 8.), (17., 15.)]);
            line(&[(9., 18.), (15., 18.)]);
            circle(12., 5., 3.);
            circle(6., 18., 3.);
            circle(18., 18., 3.);
        }
        Icon::Settings => {
            line(&[
                (9., 3.),
                (15., 3.),
                (16., 6.),
                (19., 6.),
                (21., 10.),
                (19., 12.),
                (21., 14.),
                (19., 18.),
                (16., 18.),
                (15., 21.),
                (9., 21.),
                (8., 18.),
                (5., 18.),
                (3., 14.),
                (5., 12.),
                (3., 10.),
                (5., 6.),
                (8., 6.),
                (9., 3.),
            ]);
            circle(12., 12., 3.);
        }
        Icon::Send => {
            line(&[(5., 19.), (19., 5.)]);
            line(&[(10., 5.), (19., 5.), (19., 14.)]);
        }
        Icon::Receive => {
            line(&[(19., 5.), (5., 19.)]);
            line(&[(14., 19.), (5., 19.), (5., 10.)]);
        }
        Icon::Scan => {
            line(&[(3., 8.), (3., 3.), (8., 3.)]);
            line(&[(16., 3.), (21., 3.), (21., 8.)]);
            line(&[(21., 16.), (21., 21.), (16., 21.)]);
            line(&[(8., 21.), (3., 21.), (3., 16.)]);
            line(&[(7., 12.), (17., 12.)]);
        }
        Icon::Bell => {
            line(&[
                (5., 17.),
                (7., 13.),
                (7., 7.),
                (9., 4.),
                (15., 4.),
                (17., 7.),
                (17., 13.),
                (19., 17.),
                (5., 17.),
            ]);
            line(&[(10., 20.), (14., 20.)]);
        }
        Icon::Eye | Icon::EyeOff => {
            line(&[
                (2., 12.),
                (6., 8.),
                (9., 6.),
                (15., 6.),
                (18., 8.),
                (22., 12.),
                (18., 16.),
                (15., 18.),
                (9., 18.),
                (6., 16.),
                (2., 12.),
            ]);
            circle(12., 12., 2.8);
            if matches!(glyph, Icon::EyeOff) {
                line(&[(3., 21.), (21., 3.)]);
            }
        }
        Icon::Lock => {
            rect(5., 10., 19., 21.);
            line(&[
                (8., 10.),
                (8., 6.),
                (10., 3.),
                (14., 3.),
                (16., 6.),
                (16., 10.),
            ]);
            line(&[(12., 14.), (12., 17.)]);
        }
        Icon::Chevron => {
            line(&[(6., 9.), (12., 15.), (18., 9.)]);
        }
        Icon::Arrow => {
            line(&[(4., 12.), (20., 12.)]);
            line(&[(14., 6.), (20., 12.), (14., 18.)]);
        }
        Icon::Back => {
            line(&[(20., 12.), (4., 12.)]);
            line(&[(10., 6.), (4., 12.), (10., 18.)]);
        }
        Icon::Check => {
            line(&[(5., 12.), (10., 17.), (20., 7.)]);
        }
        Icon::Copy => {
            rect(8., 8., 20., 21.);
            line(&[(5., 16.), (4., 16.), (4., 3.), (16., 3.), (16., 5.)]);
        }
        Icon::Plus => {
            line(&[(5., 12.), (19., 12.)]);
            line(&[(12., 5.), (12., 19.)]);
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
    let ink = if primary { theme.action_ink } else { theme.ink };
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let opacity = if ui.is_enabled() { 1. } else { 0.48 };
    let color = if primary { theme.action } else { theme.paper };
    let color = if response.is_pointer_button_down_on() {
        color.lerp_to_gamma(theme.teal, 0.26)
    } else {
        color
    };
    ui.painter().rect(
        rect,
        8,
        color.linear_multiply(opacity),
        Stroke::new(1., if primary { theme.action } else { theme.line }),
        StrokeKind::Inside,
    );
    let fade = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.15);
    if fade > 0. || response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            8,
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
            ink.linear_multiply(opacity),
        );
    }
    ui.painter().galley(
        rect.center() + vec2(-content_width / 2. + reserved, -text.size().y / 2.),
        text,
        ink.linear_multiply(opacity),
    );
    response
}

pub fn gradient(p: &egui::Painter, r: Rect, colors: [Color32; 2]) {
    let mut mesh = egui::Mesh::default();
    let radius = 12.;
    mesh.colored_vertex(r.center(), colors[0].lerp_to_gamma(colors[1], 0.5));
    for (corner, begin) in [
        (r.right_top() + vec2(-radius, radius), -90.),
        (r.right_bottom() - vec2(radius, radius), 0.),
        (r.left_bottom() + vec2(radius, -radius), 90.),
        (r.left_top() + vec2(radius, radius), 180.),
    ] {
        for part in 0..=8 {
            let angle = (begin + 90. * part as f32 / 8.).to_radians();
            let point = corner + vec2(angle.cos(), angle.sin()) * radius;
            mesh.colored_vertex(
                point,
                colors[0].lerp_to_gamma(colors[1], (point.x - r.left()) / r.width()),
            );
        }
    }
    let n = mesh.vertices.len() as u32;
    for i in 1..n {
        mesh.add_triangle(0, i, if i + 1 == n { 1 } else { i + 1 });
    }
    p.add(egui::Shape::mesh(mesh));
}

fn ease(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn lock_frame(progress: f32, opening: bool) -> (usize, f32) {
    let phase = progress.clamp(0., 1.);
    let press = 1. - ease(((phase - 0.64) / 0.15).abs());
    let changed = phase >= 0.64;
    (usize::from(changed == opening), 1. - 0.07 * press)
}

fn key_frame(phase: f32, opening: bool) -> (f32, f32, f32) {
    let insertion = ease(phase / 0.42) * (1. - ease((phase - 0.74) / 0.26));
    let twist = ease((phase - 0.43) / 0.21);
    let alpha = ease(phase / 0.14) * (1. - ease((phase - 0.84) / 0.16));
    let angle = 135. + if opening { 25. * twist } else { -25. * twist };
    (28. - 34. * insertion, angle.to_radians(), alpha)
}

pub fn lock_emoji(
    ui: &mut Ui,
    theme: Theme,
    sprites: &[egui::TextureHandle; 3],
    animation: Option<(f32, bool)>,
) {
    let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), 178.), egui::Sense::hover());
    let center = space.center() - vec2(0., 16.);
    let paint = ui.painter().with_clip_rect(space);
    paint.circle_filled(center, 55., theme.fill);
    paint.circle_stroke(center, 55., Stroke::new(1., theme.line));
    let (phase, opening) = animation.unwrap_or((0., true));
    let (sprite, scale) = lock_frame(phase, opening);
    let frame = Rect::from_center_size(center, Vec2::splat(82. * scale));
    if animation.is_some() {
        let (distance, angle, alpha) = key_frame(phase, opening);
        let tip = center + vec2(0., frame.height() * 0.4375 + distance);
        let (sine, cosine) = angle.sin_cos();
        let mut key = egui::Mesh::with_texture(sprites[2].id());
        let pivot = vec2(0.140625, 0.859375);
        let tint = Color32::from_white_alpha((alpha * 255.).round() as u8);
        for uv in [
            Pos2::ZERO,
            Pos2::new(1., 0.),
            Pos2::new(1., 1.),
            Pos2::new(0., 1.),
        ] {
            let local = (uv.to_vec2() - pivot) * 42.;
            key.vertices.push(egui::epaint::Vertex {
                pos: tip
                    + vec2(
                        local.x * cosine - local.y * sine,
                        local.x * sine + local.y * cosine,
                    ),
                uv,
                color: tint,
            });
        }
        key.add_triangle(0, 1, 2);
        key.add_triangle(0, 2, 3);
        paint.add(egui::Shape::mesh(key));
    }
    paint.image(
        sprites[sprite].id(),
        frame,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_sprite_swaps_once_and_keeps_identical_rest_scale() {
        assert_eq!(lock_frame(0., true), (0, 1.));
        assert_eq!(lock_frame(1., true), (1, 1.));
        assert_eq!(lock_frame(0.63, true).0, 0);
        assert_eq!(lock_frame(0.64, true).0, 1);
        assert_eq!(lock_frame(0.63, false).0, 1);
        assert_eq!(lock_frame(0.64, false).0, 0);
        assert!(lock_frame(0.64, true).1 < lock_frame(0.1, true).1);
    }

    #[test]
    fn key_moves_from_below_enters_the_base_and_turns_in_both_directions() {
        let below = key_frame(0.14, true);
        let inserted = key_frame(0.42, true);
        let unlock = key_frame(0.64, true);
        let lock = key_frame(0.64, false);
        assert!(below.0 > 0.);
        assert_eq!(inserted.0, -6.);
        assert_eq!(inserted.0, unlock.0);
        assert!(unlock.1 > inserted.1 && lock.1 < inserted.1);
        assert!(key_frame(0.90, true).0 > inserted.0);
        assert_eq!(key_frame(1., true).2, 0.);
    }

    #[test]
    fn lock_states_have_identical_solid_faces() {
        for asset in [
            include_bytes!("../../assets/lock-closed.png").as_slice(),
            include_bytes!("../../assets/lock-open.png").as_slice(),
        ] {
            let bitmap = image::load_from_memory(asset).unwrap().into_rgba8();
            assert_eq!(bitmap.dimensions(), (256, 256));
            assert_eq!(bitmap.get_pixel(80, 128).0, [249, 194, 60, 255]);
            assert_eq!(bitmap.get_pixel(176, 208).0, [249, 194, 60, 255]);
            assert_eq!(bitmap.get_pixel(128, 168).0, [249, 194, 60, 255]);
        }
    }
}
