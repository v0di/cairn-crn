use std::time::{Duration, Instant};

use eframe::egui::{self, Painter, Pos2, Rect, Shape, Stroke, vec2};

use crate::{
    Cairn,
    theme::{self, Theme},
};

pub struct Transition {
    start: Instant,
    locked: bool,
}

impl Transition {
    pub fn new(locked: bool) -> Self {
        Self {
            start: Instant::now(),
            locked,
        }
    }
}

impl Cairn {
    pub fn lock_status(&mut self, ctx: &egui::Context, t: Theme, bounds: Rect) {
        let Some(motion) = &self.lock_motion else {
            return;
        };
        let age = motion.start.elapsed().as_secs_f32();
        if age >= 1.95 {
            self.lock_motion = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        let phase = (age / 0.56).clamp(0.0, 1.0);
        let ink = if motion.locked { t.amber } else { t.green };
        egui::Area::new(egui::Id::unique("wallet-lock-status"))
            .order(egui::Order::Foreground)
            .fixed_pos(bounds.center_top() + vec2(0.0, 12.0))
            .pivot(egui::Align2::CENTER_TOP)
            .constrain_to(bounds)
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_opacity(((1.95 - age) / 0.24).clamp(0.0, 1.0));
                t.panel()
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(83.0, 44.0), egui::Sense::hover());
                            draw(
                                ui.painter(),
                                rect.left_top(),
                                phase,
                                motion.locked,
                                Stroke::new(1.8, ink),
                            );
                            ui.label(
                                theme::title(
                                    if motion.locked {
                                        "Wallet locked"
                                    } else {
                                        "Wallet unlocked"
                                    },
                                    16.0,
                                )
                                .color(ink),
                            );
                        });
                    });
            });
    }
}

fn draw(painter: &Painter, origin: Pos2, phase: f32, locked: bool, ink: Stroke) {
    let ease = |value: f32| {
        let x = value.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let turned = ease((phase - 0.28) / 0.4);
    let opening = if locked { 1.0 - turned } else { turned };
    let (sin, cos) = (23.0_f32.to_radians() * opening).sin_cos();
    let at = |x, y| origin + vec2(x, y);
    let shackle = |x: f32, y: f32| {
        let (dx, dy) = (x - 41.0, y - 24.0);
        at(41.0 + dx * cos - dy * sin, 24.0 + dx * sin + dy * cos)
    };
    painter.line_segment([shackle(41.0, 24.0), shackle(41.0, 14.0)], ink);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [
            shackle(41.0, 14.0),
            shackle(41.0, 2.0),
            shackle(21.0, 2.0),
            shackle(21.0, 14.0),
        ],
        false,
        egui::Color32::TRANSPARENT,
        ink,
    ));
    painter.line_segment([shackle(21.0, 14.0), shackle(21.0, 24.0)], ink);
    let body = Rect::from_min_max(at(16.0, 22.0), at(46.0, 41.0));
    painter.rect_filled(body, 3, ink.color.gamma_multiply(0.15));
    painter.rect_stroke(body, 3, ink, egui::StrokeKind::Inside);
    painter.circle_stroke(at(31.0, 30.0), 1.8, ink);
    painter.line_segment([at(31.0, 32.0), at(31.0, 35.0)], ink);

    let insertion = ease(phase / 0.32) * (1.0 - ease((phase - 0.7) / 0.3));
    if insertion > 0.0 {
        let twist = (std::f32::consts::PI * turned).sin() * if locked { 25.0_f32 } else { -25.0 };
        let (sin, cos) = twist.to_radians().sin_cos();
        let key = |x: f32, y: f32| {
            at(
                59.0 - insertion * 28.0 + x * cos - y * sin,
                30.0 + x * sin + y * cos,
            )
        };
        let stroke = Stroke::new(
            ink.width,
            ink.color.gamma_multiply((insertion * 2.0).min(1.0)),
        );
        painter.circle_stroke(key(19.0, 0.0), 4.0, stroke);
        painter.add(Shape::line(vec![key(0.0, 0.0), key(15.0, 0.0)], stroke));
        painter.line_segment([key(2.0, 0.0), key(2.0, 4.0)], stroke);
        painter.line_segment([key(7.0, 0.0), key(7.0, 3.0)], stroke);
    }
}
