use cairn::RunResult;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) struct Preferences {
    pub(super) theme: u8,
    pub(super) idle_minutes: u64,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: 0,
            idle_minutes: 5,
        }
    }
}

impl Preferences {
    pub(super) fn load(root: &Path) -> Self {
        File::open(root.join("desktop-appearance.json"))
            .ok()
            .and_then(|file| serde_json::from_reader::<_, Self>(file.take(4096)).ok())
            .filter(|prefs| prefs.theme <= 2 && (1..=60).contains(&prefs.idle_minutes))
            .unwrap_or_default()
    }

    pub(super) fn save(self, root: &Path) -> RunResult<()> {
        save_json(root, "desktop-appearance.json", &self)
    }
}

pub(super) fn save_json(root: &Path, filename: &str, value: &impl Serialize) -> RunResult<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let stage = root.join(format!(
        ".{filename}-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root)?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&stage)?;
    let result = (|| {
        serde_json::to_writer(&mut file, value)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&stage, root.join(filename))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&stage);
    }
    result
}

pub(super) fn appearance(root: &Path) -> &'static str {
    match Preferences::load(root).theme {
        1 => "light",
        2 => "dark",
        _ => "system",
    }
}

pub(super) fn save_appearance(root: &Path, name: &str) -> RunResult<()> {
    let mut preferences = Preferences::load(root);
    preferences.theme = match name {
        "system" => 0,
        "light" => 1,
        "dark" => 2,
        _ => return Err("appearance-save".into()),
    };
    preferences.save(root)
}

pub(super) fn save_auto_lock_minutes(root: &Path, minutes: u64) -> RunResult<()> {
    let mut preferences = Preferences::load(root);
    preferences.idle_minutes = minutes;
    preferences.save(root)
}
