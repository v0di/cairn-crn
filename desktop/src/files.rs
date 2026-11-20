use std::path::{Path, PathBuf};

use eframe::egui::Ui;
use rfd::FileDialog;

use crate::theme;

#[derive(Default)]
pub(super) struct PathField {
    text: String,
    picked: Option<PathBuf>,
}

impl PathField {
    pub fn set(&mut self, path: PathBuf) {
        self.text = path.to_string_lossy().into_owned();
        self.picked = Some(path);
    }

    pub fn path(&self) -> PathBuf {
        self.picked
            .clone()
            .unwrap_or_else(|| self.text.trim().into())
    }

    pub fn show(&mut self, ui: &mut Ui, id: &'static str, label: &str, hint: &str) -> bool {
        if theme::field(ui, id, label, &mut self.text, hint).changed() {
            self.picked = None;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy)]
pub(super) enum Picker {
    OpenWallet,
    NewWallet,
    CreateLocation,
    SaveBackup,
    RestoreBackup,
    NodeFolder,
}

impl Picker {
    pub fn choose(self, dialog: FileDialog, current: &Path, network: &str) -> Option<PathBuf> {
        let title = match self {
            Self::OpenWallet => "Select a Cairn wallet",
            Self::NewWallet => "Choose where to restore the wallet",
            Self::CreateLocation => "Choose where to save the new wallet",
            Self::SaveBackup => "Save your encrypted Cairn backup",
            Self::RestoreBackup => "Select an encrypted Cairn backup",
            Self::NodeFolder => "Select the Cairn node data folder",
        };
        let mut dialog = dialog.set_title(title);
        let start = match self {
            Self::NodeFolder => Some(current),
            Self::OpenWallet | Self::NewWallet | Self::CreateLocation => current.parent(),
            Self::SaveBackup | Self::RestoreBackup => None,
        };
        if let Some(directory) = start
            .into_iter()
            .flat_map(Path::ancestors)
            .find(|directory| directory.is_dir())
        {
            dialog = dialog.set_directory(directory);
        }
        if !matches!(self, Self::NodeFolder) {
            dialog = dialog.add_filter("Cairn wallet", &["wallet"]);
        }
        match self {
            Self::OpenWallet | Self::RestoreBackup => {
                dialog.add_filter("All files", &["*"]).pick_file()
            }
            Self::CreateLocation => dialog
                .set_file_name(current.file_name().map_or_else(
                    || format!("Cairn-{network}.wallet"),
                    |name| name.to_string_lossy().into_owned(),
                ))
                .save_file()
                .map(wallet_extension),
            Self::NewWallet | Self::SaveBackup => {
                let suffix = if matches!(self, Self::SaveBackup) {
                    "-backup"
                } else {
                    ""
                };
                dialog
                    .set_file_name(format!("cairn-{network}{suffix}.wallet"))
                    .save_file()
                    .map(wallet_extension)
            }
            Self::NodeFolder => dialog.set_can_create_directories(true).pick_folder(),
        }
    }
}

fn wallet_extension(mut path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        path.set_extension("wallet");
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_preserves_exact_paths_and_adds_a_default_wallet_extension() {
        let input = PathBuf::from("Cairn Wallets/Minha cópia.wallet");
        let mut field = PathField::default();
        field.set(input.clone());
        assert_eq!(field.path(), input);
        assert_eq!(wallet_extension("Cairn Wallets/Minha cópia".into()), input);
        assert_eq!(
            wallet_extension("backup.encrypted".into()),
            PathBuf::from("backup.encrypted")
        );
        let manual = PathField {
            text: "  Cairn Wallets/Old wallet.wallet  ".into(),
            picked: None,
        };
        assert_eq!(
            manual.path(),
            PathBuf::from("Cairn Wallets/Old wallet.wallet")
        );
    }
}
