#![forbid(unsafe_code)]

pub mod bootstrap;
pub mod operator_shell;
pub mod style;

#[doc(hidden)]
pub fn headless_frame(
    ctx: &eframe::egui::Context,
    input: eframe::egui::RawInput,
    render: impl FnMut(&mut eframe::egui::Ui),
) -> eframe::egui::FullOutput {
    let mut output = ctx.run_ui(input, render);
    output.textures_delta.clear();
    output
}
