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
        let phase = (age / 0.52).clamp(0.0, 1.0);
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
                                ui.allocate_exact_size(vec2(70.0, 29.0), egui::Sense::hover());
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
    let ease = |v: f32| v * v * (3.0 - 2.0 * v);
    let turn = ease(((phase - 0.25) / 0.5).clamp(0.0, 1.0));
    let opening = if locked { 1.0 - turn } else { turn };
    let travel = (phase * std::f32::consts::PI).sin().clamp(0.0, 1.0);
    let at = |x, y| origin + vec2(x, y);
    let lift = 5.0 * opening;
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [
            at(22.0, 12.0),
            at(22.0, -lift),
            at(8.0, -lift),
            at(8.0 - 2.0 * opening, 12.0 - lift),
        ],
        false,
        egui::Color32::TRANSPARENT,
        ink,
    ));
    painter.rect_stroke(
        Rect::from_min_max(at(5.0, 12.0), at(26.0, 26.0)),
        2,
        ink,
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(at(15.5, 18.5), 1.45, ink.color);
    painter.line_segment([at(15.5, 19.5), at(15.5, 22.5)], ink);
    if phase > 0.0 && phase < 1.0 {
        let angle = (turn - 0.5) * if locked { -1.1 } else { 1.1 } * travel;
        let (sin, cos) = angle.sin_cos();
        let key = |x: f32, y: f32| {
            at(
                61.0 - travel * 45.5 + x * cos - y * sin,
                19.0 + x * sin + y * cos,
            )
        };
        let faint = Stroke::new(ink.width, ink.color.gamma_multiply(travel.min(0.8) / 0.8));
        painter.circle_stroke(key(12.0, 0.0), 3.0, faint);
        painter.add(Shape::line(
            vec![key(9.0, 0.0), key(0.0, 0.0), key(0.0, 3.0)],
            faint,
        ));
        painter.line_segment([key(4.0, 0.0), key(4.0, 2.5)], faint);
    }
}
