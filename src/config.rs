use std::{env, fs, path::{Path, PathBuf}};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Contents of `~/.config/hearth/config.toml`. Every key is optional.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Pinned Proton directory name, e.g. `GE-Proton11-20-x86_64`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proton: Option<String>,
    /// Wine prefix. Defaults to the one Omarchy's Battle.net installer creates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<PathBuf>,
    /// Where Proton versions are installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proton_dir: Option<PathBuf>,
    /// The umu-run executable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub umu_run: Option<PathBuf>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("invalid config {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("config path has no parent")?;
        fs::create_dir_all(dir)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, toml::to_string(self)?)?;
        fs::rename(&tmp, path).with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn prefix(&self) -> Result<PathBuf> {
        self.prefix.clone().map_or_else(|| Ok(home()?.join("Games/battlenet")), Ok)
    }

    pub fn proton_dir(&self) -> Result<PathBuf> {
        self.proton_dir
            .clone()
            .map_or_else(|| Ok(home()?.join(".local/share/Steam/compatibilitytools.d")), Ok)
    }

    pub fn umu_run(&self) -> PathBuf {
        self.umu_run.clone().unwrap_or_else(|| "umu-run".into())
    }
}

fn home() -> Result<PathBuf> {
    env::var_os("HOME").map(PathBuf::from).context("HOME is not set")
}

fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    match env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()) {
        Some(p) => Ok(p),
        None => Ok(home()?.join(fallback)),
    }
}

pub fn config_path() -> Result<PathBuf> {
    Ok(xdg("XDG_CONFIG_HOME", ".config")?.join("hearth/config.toml"))
}

pub fn log_dir() -> Result<PathBuf> {
    Ok(xdg("XDG_STATE_HOME", ".local/state")?.join("hearth"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_default_and_save_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/config.toml");
        assert_eq!(Config::load(&path).unwrap(), Config::default());
        let cfg = Config { proton: Some("GE-Proton11-20-x86_64".into()), prefix: Some("/p".into()), ..Default::default() };
        cfg.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), cfg);
    }

    #[test]
    fn typos_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "protn = \"x\"").unwrap();
        assert!(Config::load(&path).is_err());
    }
}
