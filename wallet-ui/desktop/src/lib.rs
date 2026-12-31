#![forbid(unsafe_code)]

pub mod bootstrap;
pub mod operator_settings;
pub mod operator_shell;
pub mod preferences;
pub mod style;

pub fn format_amount(value: Option<&str>) -> String {
    let Some(raw) = value.and_then(|text| text.parse::<i128>().ok()) else {
        return "—".into();
    };
    let units = raw.unsigned_abs();
    let total = (units / 100_000_000).to_string();
    let mut grouped = String::new();
    for (i, ch) in total.chars().enumerate() {
        if i != 0 && (total.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let fraction = units % 100_000_000;
    let prefix = if raw < 0 { "−" } else { "" };
    if fraction == 0 {
        return format!("{prefix}{grouped}.00");
    }
    let padded = format!("{fraction:08}");
    let end = padded.trim_end_matches('0').len().max(2);
    format!("{prefix}{grouped}.{}", &padded[..end])
}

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
