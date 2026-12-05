//! Render native UI fixtures with synthetic state. Excluded from regular builds.
use super::*;
use image::ImageEncoder;

struct Capture {
    app: App,
    root: PathBuf,
    theme: Theme,
    output: Option<PathBuf>,
    started: Instant,
}

impl eframe::App for Capture {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.app.shell(ui, self.theme);
        let ctx = ui.ctx().clone();
        if self.started.elapsed() >= Duration::from_millis(700) {
            if let Some(output) = self.output.take() {
                let viewport = ctx.clone();
                ctx.request_screenshot(move |source| {
                    let bytes: Vec<_> = source
                        .pixels
                        .iter()
                        .flat_map(|pixel| pixel.to_array())
                        .collect();
                    let saved = std::fs::OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .open(output)
                        .map_err(image::ImageError::IoError)
                        .and_then(|file| {
                            image::codecs::png::PngEncoder::new(file).write_image(
                                &bytes,
                                source.width() as u32,
                                source.height() as u32,
                                image::ExtendedColorType::Rgba8,
                            )
                        });
                    if let Err(error) = saved {
                        eprintln!("Could not save UI fixture: {error}");
                    }
                    viewport.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(super) fn launch() -> Option<eframe::Result> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first()?.as_os_str() != "--fixture" {
        return None;
    }
    Some((|| {
        let invalid = || {
            eframe::Error::AppCreation(
                "Use --fixture SCREEN light|dark WIDTH HEIGHT OUTPUT.png".into(),
            )
        };
        let [_, view, theme, width, height, output] = args.as_slice() else {
            return Err(invalid());
        };
        let (page, overlay) = match view.to_str() {
            Some("overview") => (Page::Overview, None),
            Some("unlock") => (Page::Overview, Some(Overlay::Unlock)),
            Some("lock") => (Page::Overview, Some(Overlay::Lock)),
            Some("activity") => (Page::Activity, None),
            Some("transaction") => (Page::Activity, Some(Overlay::Transaction)),
            Some("send") => (Page::Send, None),
            Some("review" | "authorize") => (Page::Send, None),
            Some("receive") => (Page::Receive, None),
            Some("network") => (Page::Network, None),
            Some("connection") => (Page::Network, Some(Overlay::NodeStatus)),
            Some("node-details") => (Page::Network, Some(Overlay::SavedNode)),
            Some("local-picker") => (Page::Network, Some(Overlay::LocalNode)),
            Some("create-node") => (Page::Network, Some(Overlay::CreateNode)),
            Some("wallets") => (Page::Overview, Some(Overlay::Wallets)),
            Some("create") => (Page::Overview, Some(Overlay::Create)),
            Some("restore") => (Page::Overview, Some(Overlay::Restore)),
            Some("mining") => (Page::Mining, None),
            Some("settings") => (Page::Settings, None),
            _ => return Err(invalid()),
        };
        let dark = match theme.to_str() {
            Some("light") => false,
            Some("dark") => true,
            _ => return Err(invalid()),
        };
        let review = matches!(view.to_str(), Some("review" | "authorize"));
        let authorize = view == "authorize";
        let size = |value: &std::ffi::OsStr| {
            value
                .to_str()?
                .parse::<u16>()
                .ok()
                .filter(|n| (420..=2400).contains(n))
                .map(f32::from)
        };
        let dimensions = [
            size(width).ok_or_else(invalid)?,
            size(height).ok_or_else(invalid)?,
        ];
        let output = PathBuf::from(output);
        if !output.is_absolute() || output.exists() {
            return Err(invalid());
        }
        eframe::run_native(
            "Cairn — synthetic UI fixture",
            eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size(dimensions)
                    .with_clamp_size_to_monitor_size(false),
                ..Default::default()
            },
            Box::new(move |context| {
                let root =
                    std::env::temp_dir().join(format!("cairn-ui-capture-{}", std::process::id()));
                std::fs::create_dir(&root)?;
                let mut app = App::new(&context.egui_ctx, root.clone(), Network::Regtest, false);
                app.send.take();
                app.receive.take();
                if let Some(worker) = app.worker.take() {
                    let _ = worker.join();
                }
                app.page = page;
                app.refreshing = false;
                app.profile = json!({"hasWallet":true,"locked":false,"name":"Sample wallet","network":"regtest",
                    "address":crypto::address(Network::Regtest,&[1;64]),"walletId":"illustration.wallet",
                    "wallets":[{"id":"illustration.wallet","name":"Sample wallet","address":crypto::address(Network::Regtest,&[1;64]),"active":true}],
                    "nodes":[{"id":"example","name":"Sample wallet endpoint","network":"regtest","local":false,"active":true}]});
                app.wallet = json!({"balance":{"spendable":"42575000000","confirmed":"47575000000","immature":"5000000000","reserved":"0","unconfirmed":"25000000"},
                    "history":{"entries":[
                        {"net":"5000000000","txid":"4".repeat(128),"coinbase":true,"status":"immature","time":1796328200,"confirmations":1},
                        {"net":"25000000","txid":"3".repeat(128),"status":"pending","time":1796328000,"confirmations":0},
                        {"net":"-1250000","txid":"2".repeat(128),"status":"confirmed","time":1796300000,"confirmations":6},
                        {"net":"1000000000","txid":"1".repeat(128),"status":"confirmed","time":1796290000,"confirmations":18}]}});
                app.contact = Some(Instant::now());
                app.node = json!({"state":"connected","nodeType":"wallet","chain":{"height":144}});
                if page == Page::Network {
                    app.node = json!({"state":"connected","nodeType":"local","chain":{
                        "height":144,"connections":2,"mempool":1,"nextBlockWork":"4","chainWork":"580",
                        "tip":"4".repeat(128)},"lastContact":1796414600});
                    let profile = json!({"id":"local-fixture","name":"Regtest archive","network":"regtest","local":true,
                        "active":true,"state":"running","chain":app.node["chain"],"listen":"127.0.0.1:39703",
                        "bytes":524288,"configuration":{"directory":"Example / nodes / regtest"}});
                    app.local_profiles = vec![
                        profile.clone(),
                        json!({"id":"stopped-fixture","name":"Testnet archive",
                        "network":"testnet","local":true,"state":"stopped","active":false}),
                    ];
                    app.profile["nodes"][0]["active"] = json!(false);
                    if overlay == Some(Overlay::SavedNode) {
                        app.selected_detail = profile;
                    }
                    app.directory = Some("Example / nodes / regtest".into());
                    app.launch_name = "Regtest archive".into();
                }
                if review {
                    app.review = json!({"approval":"fixture-only","address":crypto::address(Network::Regtest,&[2;64]),
                        "amount":"250000000","fee":"4800","total":"250004800","inputs":1});
                    app.authorize_review = authorize;
                }
                if let Some(overlay) = overlay {
                    if overlay == Overlay::Unlock {
                        app.profile["locked"] = json!(true);
                        app.profile["address"] = Value::Null;
                        app.clear_private();
                    } else if overlay == Overlay::Transaction {
                        app.selected_detail = app.wallet["history"]["entries"][2].clone();
                    }
                    app.open_overlay(overlay);
                }
                Ok(Box::new(Capture {
                    app,
                    root,
                    theme: Theme::new(dark),
                    output: Some(output),
                    started: Instant::now(),
                }))
            }),
        )
    })())
}
