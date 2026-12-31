use crate::{
    preferences,
    style::{self, Theme},
};
use eframe::egui::{self, RichText, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    ask_before_close: bool,
    refresh_ms: u64,
    theme: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ask_before_close: true,
            refresh_ms: 250,
            theme: 0,
        }
    }
}

impl Options {
    fn theme(self) -> egui::ThemePreference {
        match self.theme {
            1 => egui::ThemePreference::Light,
            2 => egui::ThemePreference::Dark,
            _ => egui::ThemePreference::System,
        }
    }
}

#[derive(Default)]
pub struct Settings {
    root: Option<PathBuf>,
    options: Options,
    prompting: bool,
    error: Option<&'static str>,
}

const FILE: &str = "operator-ui-v1.json";

impl Settings {
    pub fn load(root: &Path) -> Self {
        let mut settings = Self {
            root: Some(root.to_owned()),
            ..Self::default()
        };
        match std::fs::File::open(root.join(FILE)) {
            Ok(file) => {
                use std::io::Read;
                let value: Result<Options, _> = serde_json::from_reader(file.take(4097));
                match value {
                    Ok(value)
                        if value.theme <= 2 && matches!(value.refresh_ms, 250 | 1000 | 2000) =>
                    {
                        settings.options = value
                    }
                    _ => settings.error = Some("Settings could not be read. Using safe defaults."),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                settings.error = Some("Settings storage is unavailable. Using safe defaults.")
            }
        }
        settings
    }

    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(self.options.theme());
    }

    pub fn refresh(&self, busy: bool) -> Duration {
        Duration::from_millis(if busy { 250 } else { self.options.refresh_ms })
    }

    pub fn should_stop(
        &mut self,
        ctx: &egui::Context,
        active: bool,
        closing: bool,
        message: &str,
    ) -> bool {
        if !active {
            self.prompting = false;
            return false;
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if closing {
                self.prompting = false;
                return false;
            }
            if !self.options.ask_before_close {
                self.prompting = false;
                return true;
            }
            self.prompting = true;
        }
        if !self.prompting {
            return false;
        }
        let theme = Theme::new(ctx.global_style().visuals.dark_mode);
        let result = style::dialog(ctx, theme, "operator-close", 356., |ui| {
            ui.label(style::heading("Stop and close?", 21., theme.ink));
            ui.label(RichText::new(message).color(theme.quiet));
            style::control_row(ui, |ui| {
                if style::action(ui, theme, "Keep running", None, true, vec2(124., 38.)).clicked() {
                    return Some(false);
                }
                if style::action(ui, theme, "Stop and close", None, false, vec2(132., 38.))
                    .clicked()
                {
                    return Some(true);
                }
                None
            })
            .inner
        });
        if result.inner.is_some() || result.should_close() {
            self.prompting = false;
        }
        result.inner == Some(true)
    }

    fn save(&mut self, next: Options) {
        if self
            .root
            .as_ref()
            .is_some_and(|root| preferences::save_json(root, FILE, &next).is_ok())
        {
            self.options = next;
            self.error = None;
        } else {
            self.error = Some("Could not save settings. Previous choices are still active.");
        }
    }

    pub fn show(&mut self, ui: &mut Ui, theme: Theme, app: &str, consequence: &str) {
        let mut next = self.options;
        preference_row(
            ui,
            theme,
            "Closing the app",
            consequence,
            &[("Ask first", true), ("Stop and close", false)],
            &mut next.ask_before_close,
        );
        preference_row(
            ui,
            theme,
            "Dashboard refresh",
            "Changes how often live figures refresh. Background work continues at its usual pace.",
            &[("250 ms", 250), ("1 sec", 1000), ("2 sec", 2000)],
            &mut next.refresh_ms,
        );
        if let Some(choice) = style::appearance(ui, theme, self.options.theme()) {
            next.theme = match choice {
                egui::ThemePreference::System => 0,
                egui::ThemePreference::Light => 1,
                egui::ThemePreference::Dark => 2,
            };
        }
        if next != self.options {
            self.save(next);
            self.apply(ui.ctx());
        }
        if let Some(error) = self.error {
            style::signal(ui, theme, error, theme.amber, 13.);
        }
        ui.label(
            RichText::new(format!("Cairn {app} · {}", env!("CARGO_PKG_VERSION")))
                .color(theme.quiet)
                .size(12.),
        );
    }
}

fn preference_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: Theme,
    title: &str,
    detail: &str,
    choices: &[(&str, T)],
    selected: &mut T,
) {
    style::card(ui, theme, 12, |ui| {
        let width = if choices.len() == 2 { 146. } else { 94. };
        let mut buttons = |ui: &mut Ui| {
            for (label, choice) in choices {
                if style::action(
                    ui,
                    theme,
                    label,
                    None,
                    *selected == *choice,
                    vec2(width, 34.),
                )
                .clicked()
                {
                    *selected = *choice;
                }
            }
        };
        if ui.available_width() >= 520. {
            ui.horizontal(|ui| {
                ui.label(style::heading(title, 15., theme.ink));
                let gap = ui.spacing().item_spacing.x;
                ui.add_space(
                    (ui.available_width()
                        - width * choices.len() as f32
                        - gap * (choices.len() - 1) as f32)
                        .max(0.),
                );
                buttons(ui);
            });
        } else {
            ui.label(style::heading(title, 15., theme.ink));
            style::control_row(ui, buttons);
        }
        ui.label(RichText::new(detail).color(theme.quiet));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_choices_are_validated_and_failed_writes_leave_preferences_intact()
    -> cairn::RunResult<()> {
        let root = std::env::temp_dir().join(format!(
            "cairn-ui-settings-{}-{}",
            std::process::id(),
            cairn::now()
        ));
        std::fs::create_dir(&root)?;
        let mut settings = Settings::load(&root);
        let options = Options {
            ask_before_close: false,
            refresh_ms: 2000,
            theme: 2,
        };
        settings.save(options);
        let mut reopened = Settings::load(&root);
        assert_eq!(reopened.options, options);
        assert_eq!(reopened.refresh(false), Duration::from_secs(2));
        assert_eq!(reopened.refresh(true), Duration::from_millis(250));
        let invalid = root.join(FILE);
        reopened.root = Some(invalid.clone());
        reopened.save(Options::default());
        assert!(reopened.error.is_some());
        assert_eq!(reopened.options, options);
        assert_eq!(Settings::load(&root).options, options);
        std::fs::write(&invalid, b"{")?;
        let failed = Settings::load(&root);
        assert_eq!(failed.options, Options::default());
        assert!(failed.error.is_some());
        std::fs::remove_file(invalid)?;
        std::fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn close_and_refresh_buttons_stay_on_their_rows() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        for width in [450., 980.] {
            let mut settings = Settings::default();
            let output = crate::headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 650.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let theme = Theme::new(false);
                        theme.apply(ui);
                        settings.show(ui, theme, "Node", "Stops all nodes.");
                    });
                },
            );
            let center = |label: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => {
                            Some(text.pos + text.galley.size() / 2.)
                        }
                        _ => None,
                    })
                    .expect(label)
            };
            for row in [
                &["Ask first", "Stop and close"][..],
                &["250 ms", "1 sec", "2 sec"],
                &["System", "Light", "Dark"],
            ] {
                for pair in row.windows(2) {
                    let left = center(pair[0]);
                    let right = center(pair[1]);
                    assert!(
                        (left.y - right.y).abs() < 1.,
                        "misaligned {pair:?} at {width}"
                    );
                    assert!(right.x > left.x && right.x < width);
                }
            }
        }
    }

    #[test]
    fn closing_requires_a_decision_and_repeated_requests_do_not_stop_active_work() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut settings = Settings::default();
        for ask in [true, true, false] {
            settings.options.ask_before_close = ask;
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .events
                .push(egui::ViewportEvent::Close);
            let mut stop = false;
            let output = crate::headless_frame(&ctx, input, |ui| {
                stop = settings.should_stop(ui.ctx(), true, false, "Stop active sessions");
            });
            assert_eq!(stop, !ask);
            assert!(
                output.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .iter()
                    .any(|command| matches!(command, egui::ViewportCommand::CancelClose))
            );
            assert_eq!(settings.prompting, ask);
        }
    }
}
