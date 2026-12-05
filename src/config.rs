//! Folder configuration (~/.config/upnext/config.json).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    /// Where new episodes land (e.g. Telegram's download folder). Files here can be moved to `library`.
    pub downloads: PathBuf,
    /// Long-term storage (e.g. a folder on a second drive). Shows get their own subfolder here.
    pub library: PathBuf,
    /// Player binary. Only VLC's history is understood for automatic progress.
    #[serde(default = "default_player")]
    pub player: String,
}

fn default_player() -> String {
    "vlc".into()
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

pub fn config_file() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("upnext/config.json")
}
pub fn state_file() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("upnext/state.json")
}
pub fn thumb_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("upnext/thumbs")
}
pub fn vlc_history() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("vlc/vlc-qt-interface.conf")
}

impl Default for Config {
    fn default() -> Self {
        let h = home();
        Config { downloads: h.join("Downloads"), library: h.join("Videos"), player: default_player() }
    }
}

impl Config {
    /// The saved config. Before setup has run this is just the defaults; nothing is written.
    fn load() -> Config {
        let path = config_file();
        let Ok(txt) = std::fs::read_to_string(&path) else { return Config::default() };
        serde_json::from_str(&txt).unwrap_or_else(|e| {
            eprintln!("upnext: ignoring invalid {}: {e}", path.display());
            Config::default()
        })
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = config_file();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(self).unwrap_or_default())
    }

    /// Whether downloads and library are separate places, so "Move to library" makes sense.
    pub fn can_move(&self) -> bool {
        self.downloads != self.library && self.library.is_dir()
    }

    pub fn sources(&self) -> Vec<&Path> {
        let mut v: Vec<&Path> = vec![&self.downloads, &self.library];
        // If one folder is inside the other, only walk the outer one.
        if self.downloads.starts_with(&self.library) {
            v.remove(0);
        } else if self.library.starts_with(&self.downloads) {
            v.remove(1);
        }
        v
    }

    pub fn in_downloads(&self, p: &Path) -> bool {
        self.downloads != self.library && p.starts_with(&self.downloads)
    }
}

static CONFIG: LazyLock<RwLock<Arc<Config>>> = LazyLock::new(|| RwLock::new(Arc::new(Config::load())));

pub fn cfg() -> Arc<Config> {
    CONFIG.read().unwrap().clone()
}

/// Save a new config and make it the live one.
pub fn set(c: Config) -> std::io::Result<()> {
    c.save()?;
    *CONFIG.write().unwrap() = Arc::new(c);
    Ok(())
}

/// No config file yet: this is a first run and setup should be shown.
pub fn first_run() -> bool {
    !config_file().exists()
}
