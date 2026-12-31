#[cfg(feature = "visual-fixtures")]
use std::{ffi::OsString, path::PathBuf};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use cairn::node::{LocalStatus, Peer, Status};
use eframe::egui;

use super::{Connection, Launch, NodeApp, NodeSession, Screen, Snapshot};
#[cfg(feature = "visual-fixtures")]
use super::{options, style};

#[cfg(feature = "visual-fixtures")]
pub(super) fn run() -> Option<eframe::Result<()>> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    args.first()
        .is_some_and(|arg| arg == "--fixture")
        .then(|| capture(&args[1..]))
}

#[cfg(feature = "visual-fixtures")]
fn capture(args: &[OsString]) -> eframe::Result<()> {
    let usage = || {
        eframe::Error::AppCreation(
            "Usage: cairn-node-desktop --fixture overview|setup|network|settings light|dark WIDTH HEIGHT OUTPUT.png".into(),
        )
    };
    let [screen, theme, width, height, path] = args else {
        return Err(usage());
    };
    let screen = match screen.to_str() {
        Some("overview") => Screen::Overview,
        Some("setup") => Screen::Network,
        Some("network") => Screen::Network,
        Some("blockchain") => Screen::Blockchain,
        Some("settings") => Screen::Settings,
        _ => return Err(usage()),
    };
    let appearance = match theme.to_str() {
        Some("light") => egui::ThemePreference::Light,
        Some("dark") => egui::ThemePreference::Dark,
        _ => return Err(usage()),
    };
    let size = |arg: &OsString| {
        arg.to_str()
            .and_then(|value| value.parse::<u16>().ok())
            .filter(|value| (450..=1600).contains(value))
            .map(f32::from)
            .ok_or_else(usage)
    };
    let output = PathBuf::from(path);
    if output.exists() || output.extension().is_none_or(|ext| ext != "png") {
        return Err(usage());
    }
    let mut options = options();
    options.viewport = options
        .viewport
        .with_inner_size([size(width)?, size(height)?])
        .with_active(false)
        .with_visible(false)
        .with_clamp_size_to_monitor_size(false);
    let setup = args[0] == "setup";
    eframe::run_native(
        "CAIRN Node visual fixture",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            style::fonts(ctx);
            ctx.set_theme(appearance);
            let close = ctx.clone();
            ctx.request_screenshot(move |image| {
                let rgba: Vec<_> = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                image::save_buffer(
                    output,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .expect("save Node visual fixture");
                close.send_viewport_cmd(egui::ViewportCommand::Close);
            });
            let mut app = example(screen, appearance);
            if setup {
                app.add_node();
            }
            Ok(Box::new(app))
        }),
    )
}

pub(super) fn example(screen: Screen, _appearance: egui::ThemePreference) -> NodeApp {
    let mut app = NodeApp {
        screen,
        directory: "Cairn profiles / Local regtest".into(),
        open_peers: true,
        ..Default::default()
    };
    if matches!(
        screen,
        Screen::Overview | Screen::Network | Screen::Blockchain
    ) {
        let listener = "[::1]:49371".parse().expect("example endpoint");
        let peer = Peer {
            network: app.network,
            endpoint: listener,
            id: [0x5a; 64],
        };
        app.services.wallet_sync = true;
        let snapshot = Arc::new(Snapshot {
            connection: Some(Arc::new(Connection {
                access: None,
                listener,
                peer,
                started: Instant::now() - Duration::from_secs(384),
                bootstrap_count: 2,
                prune: None,
            })),
            status: Some(Arc::new(LocalStatus {
                status: Status {
                    height: 184,
                    tip: [0x9b; 64],
                },
                pending: 7,
                chain_work: "49840".into(),
                next_block_work: "256".into(),
                peer_count: 3,
                peer_sessions: 4,
                sync: cairn::node::PeerSync::Checked,
                last_peer_check: Some(cairn::now().saturating_sub(12)),
                peer_issue: None,
                pruned_storage: None,
            })),
            bytes: Some(18_874_368),
            traffic: cairn::traffic::Report {
                aggregate: cairn::traffic::Reading {
                    total: cairn::traffic::Bytes {
                        downloaded: 7_623_010,
                        uploaded: 143_000,
                    },
                    per_second: Some(cairn::traffic::Bytes {
                        downloaded: 184_200,
                        uploaded: 4_512,
                    }),
                },
                ..Default::default()
            },
            ..Snapshot::default()
        });
        let config = Launch {
            network: app.network,
            directory: app.directory.clone().into(),
            bind: listener,
            advertise: Some(listener),
            bootstrap: Vec::new(),
            wallet_ids: [[0x37; 64]].into(),
            open_peers: true,
            prune: None,
        };
        app.nodes.0.push(NodeSession {
            config: config.clone(),
            services: app.services,
            job: None,
            snapshot,
            error: None,
        });
        app.nodes.0.push(NodeSession {
            config: Launch {
                bind: "[::1]:49372".parse().expect("example endpoint"),
                advertise: None,
                network: cairn::Network::Testnet,
                directory: "Cairn profiles / Testnet archive".into(),
                ..config
            },
            services: cairn::node::PublicServices::default(),
            job: None,
            snapshot: Arc::default(),
            error: None,
        });
        app.select(0);
    }
    if screen == Screen::Blockchain {
        let block = cairn::ledger::Block::genesis(app.network);
        app.inspection.input = "0".into();
        app.inspection.result = Some(Ok(cairn::node::BlockInspection {
            id: block.header.id(),
            active: true,
            next: None,
            tip_height: 0,
            encoded_bytes: block.encode().len(),
            block,
        }));
    }
    app
}
