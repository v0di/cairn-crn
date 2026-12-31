use super::{Activity, ActivityKind, MinerApp, Peer, Screen, operator_shell, style};
use eframe::egui;
use std::{ffi::OsString, path::PathBuf, time::Duration};

pub(super) fn run() -> Option<eframe::Result<()>> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|flag| flag == "--fixture") {
        Some(capture(&args[1..]))
    } else {
        None
    }
}

fn capture(args: &[OsString]) -> eframe::Result<()> {
    let usage = || {
        eframe::Error::AppCreation(
            "Usage: cairn-miner-desktop --fixture SCREEN light|dark WIDTH HEIGHT OUTPUT.png".into(),
        )
    };
    let [screen, theme, width, height, output] = args else {
        return Err(usage());
    };
    let screen = match screen.to_str() {
        Some("overview") => Screen::Overview,
        Some("mining") => Screen::Mining,
        Some("connections") => Screen::Connections,
        Some("activity") => Screen::Activity,
        Some("settings") => Screen::Settings,
        _ => return Err(usage()),
    };
    let theme = match theme.to_str() {
        Some("light") => egui::ThemePreference::Light,
        Some("dark") => egui::ThemePreference::Dark,
        _ => return Err(usage()),
    };
    let dimension = |value: &OsString| {
        value
            .to_str()
            .and_then(|text| text.parse::<u16>().ok())
            .filter(|value| (450..=1600).contains(value))
            .map(f32::from)
            .ok_or_else(usage)
    };
    let size = [dimension(width)?, dimension(height)?];
    let output = PathBuf::from(output);
    if output.exists() || output.extension().is_none_or(|ext| ext != "png") {
        return Err(usage());
    }
    let mut options = operator_shell::options(include_bytes!("../assets/cairn-miner.png"));
    options.viewport = options
        .viewport
        .with_inner_size(size)
        .with_active(false)
        .with_visible(false)
        .with_clamp_size_to_monitor_size(false);
    eframe::run_native(
        "CAIRN Miner visual fixture",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            style::fonts(ctx);
            ctx.set_theme(theme);
            let close = ctx.clone();
            ctx.request_screenshot(move |image| {
                let rgba: Vec<_> = image
                    .pixels
                    .iter()
                    .flat_map(|color| color.to_array())
                    .collect();
                image::save_buffer(
                    output,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .expect("save Miner visual fixture");
                close.send_viewport_cmd(egui::ViewportCommand::Close);
            });
            Ok(Box::new(example(screen, theme)))
        }),
    )
}

fn example(screen: Screen, _appearance: egui::ThemePreference) -> MinerApp {
    let mut app = MinerApp::default();
    app.endpoints.push(Peer {
        network: app.network,
        endpoint: "127.0.0.1:49371".parse().expect("fixture endpoint"),
        id: [0x5a; 64],
    });
    app.screen = screen;
    if screen == Screen::Activity {
        app.expanded_block = Some([0xaf; 64]);
    }
    if screen == Screen::Connections {
        app.endpoints.push(Peer {
            network: app.network,
            endpoint: "[::1]:49372".parse().expect("fixture endpoint"),
            id: [0x71; 64],
        });
    }
    app.cpu_capacity = 8;
    app.workers = 4;
    app.memory_mib = 256;
    app.last_session.samples.extend([
        32., 35., 33., 42., 40., 38., 48., 45., 51., 46., 49., 47., 50., 46., 48.,
    ]);
    app.last_session.hashes = 8136;
    app.last_session.hashing_time = Duration::from_secs(180);
    app.last_session.elapsed = Duration::from_secs(189);
    app.last_session.height = Some(184);
    app.last_session.accepted = 2;
    if matches!(screen, Screen::Connections) {
        app.discoveries.push(Peer {
            network: app.network,
            endpoint: "192.0.2.90:49371".parse().unwrap(),
            id: [53; 64],
        });
    }
    if matches!(screen, Screen::Mining | Screen::Overview) {
        if screen == Screen::Overview {
            app.last_session.stage = super::Stage::Hashing;
        }
        app.last_session.peers = 2;
        let mut header = cairn::ledger::Block::genesis(app.network).header;
        header.height = 184;
        header.parent = [0x9b; 64];
        app.last_session.template = Some(std::sync::Arc::new(cairn::miner::TemplateDetails {
            source: app.endpoints[0],
            request_time: Duration::from_millis(18),
            subsidy: cairn::ledger::subsidy(header.height),
            header,
            coinbase: [0x75; 64],
            offered_transactions: 3,
            offered_fees: 7000,
        }));
        app.last_session.workers = std::sync::Arc::new(
            (0..4)
                .map(|index| cairn::pow::WorkerBatch {
                    first: 64 + index,
                    last: 124 + index,
                    stride: 4,
                    attempts: 16,
                    elapsed: Duration::from_millis(1180 + 22 * index),
                })
                .collect(),
        );
    }
    for (at, height, id) in [(1796500860, 183, 0xaf), (1796500792, 182, 0x3e)] {
        app.last_session.activity.push_back(Activity {
            at,
            kind: ActivityKind::Accepted {
                height,
                id: [id; 64],
                details: cairn::miner::BlockDetails {
                    transactions: 4,
                    fees: 7000,
                    reward: 5_000_007_000,
                    bytes: 18_540,
                    timestamp: at,
                    nonce: 73,
                },
            },
        });
    }
    app
}
