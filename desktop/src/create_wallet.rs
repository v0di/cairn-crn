use std::path::{Path, PathBuf};

use cairn_rust::{consensus::Network, store, wallet};
use eframe::egui;
use zeroize::{Zeroize, Zeroizing};

use super::{
    Cairn, Theme, dashboard::network_name, files::PathField, finish_wallet, password_field,
};
use crate::{files::Picker, theme};

pub(super) struct NewWallet {
    pub network: &'static str,
    pub path: PathField,
    pub error: String,
    pub(super) password: Zeroizing<String>,
    pub(super) confirmation: Zeroizing<String>,
    password_visible: bool,
    confirmation_visible: bool,
}

impl NewWallet {
    pub fn new(root: &Path, network: &'static str) -> Self {
        let mut path = PathField::default();
        path.set(suggested_path(root, network));
        Self {
            network,
            path,
            error: String::new(),
            password: Zeroizing::default(),
            confirmation: Zeroizing::default(),
            password_visible: false,
            confirmation_visible: false,
        }
    }
}

fn suggested_path(root: &Path, network: &str) -> PathBuf {
    let directory = root.join(
        Network::named(network)
            .expect("supported network")
            .storage_name(),
    );
    let label = network_name(network);
    for number in 1..=100 {
        let stem = if number == 1 {
            format!("Cairn {label}")
        } else {
            format!("Cairn {label} {number}")
        };
        let path = directory.join(format!("{stem}.wallet"));
        if !path.exists() {
            return path;
        }
    }
    directory.join(format!("Cairn {label} new.wallet"))
}

impl Cairn {
    pub(super) fn create_wallet_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some(creation) = &mut self.creation else {
            return;
        };
        let busy = self.task.is_some();
        let mut browse = false;
        let mut create = false;
        let mut cancel = false;
        let dialog = egui::Modal::new(egui::Id::unique("create_wallet_dialog"))
            .frame(t.panel())
            .show(ctx, |ui| {
                t.apply(ui);
                ui.set_width((ctx.content_rect().width() - 72.0).clamp(220.0, 440.0));
                ui.label(theme::title("Create a wallet", 25.0));
                ui.add_enabled_ui(!busy, |ui| {
                    ui.label(theme::title("Network", 15.0));
                    let previous = creation.network;
                    egui::ComboBox::from_id_salt("new_wallet_network")
                        .selected_text(network_name(creation.network))
                        .width(168.0)
                        .show_ui(ui, |ui| {
                            for network in ["regtest", "testnet", "mainnet"] {
                                ui.selectable_value(
                                    &mut creation.network,
                                    network,
                                    network_name(network),
                                );
                            }
                        });
                    if creation.network != previous {
                        creation
                            .path
                            .set(suggested_path(&self.root, creation.network));
                        creation.error.clear();
                        creation.password_visible = false;
                        creation.confirmation_visible = false;
                    }
                    creation.path.show(
                        ui,
                        "creation_file",
                        "Wallet file location",
                        "Choose a location",
                    );
                    browse = theme::action(ui, t, "Choose location…", false).clicked();
                    password_field(
                        ui,
                        t,
                        &mut creation.password,
                        &mut creation.password_visible,
                        "New password",
                    );
                    password_field(
                        ui,
                        t,
                        &mut creation.confirmation,
                        &mut creation.confirmation_visible,
                        "Confirm password",
                    );
                    if !creation.error.is_empty() {
                        ui.label(theme::title(&creation.error, 14.0).color(t.error));
                    }
                    ui.add_space(5.0);
                    ui.horizontal_wrapped(|ui| {
                        create = theme::action(ui, t, "Create wallet", true).clicked();
                        cancel = theme::action(ui, t, "Cancel", false).clicked();
                    });
                });
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Working…");
                    });
                }
            });
        if !busy && (cancel || dialog.should_close()) {
            self.creation = None;
        } else if browse {
            self.picker = Some(Picker::CreateLocation);
        } else if create {
            self.submit_new_wallet(ctx);
        }
    }

    pub(super) fn submit_new_wallet(&mut self, ctx: &egui::Context) {
        let Some(creation) = &mut self.creation else {
            return;
        };
        let file = creation.path.path();
        if file.as_os_str().is_empty() {
            creation.error = "Choose where to save the new wallet.".into();
            return;
        }
        if !(12..=1024).contains(&creation.password.len()) {
            creation.error = "Use a wallet password between 12 and 1,024 bytes.".into();
            return;
        }
        if *creation.password != *creation.confirmation {
            creation.error = "The passwords do not match.".into();
            return;
        }
        let net = Network::named(creation.network).expect("listed network");
        let settings = self.root.join(
            Network::named(creation.network)
                .expect("supported network")
                .storage_name(),
        );
        let node = if creation.network == self.network {
            self.profile.path()
        } else {
            settings.join("node-v2")
        };
        let password = Zeroizing::new(std::mem::take(&mut *creation.password).into_bytes());
        creation.confirmation.zeroize();
        creation.error.clear();
        self.start(ctx, move || {
            if file.try_exists()? {
                return Err("That wallet file already exists. Choose another location.".into());
            }
            if let Some(parent) = file
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                store::private_directory(parent)?;
            }
            let address = wallet::create(&file, net, &password)?;
            drop(password);
            Ok(finish_wallet(
                net,
                &node,
                &settings,
                &file,
                address,
                "Wallet created.",
            ))
        });
    }
}
