// SPDX-License-Identifier: GPL-3.0-or-later
//! What the player chose.

use crate::update::{Choice, Server};
use importator_format::{Region, Ruleset};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// Where prices come from until there is a public server: the Phase 2 folder on this computer.
const SERVER: &str = "http://127.0.0.1:8642/v1/";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Only set by hand. Without it, the built-in address is used, so that a new version can bring
    /// a new one.
    pub server: Option<String>,
    pub folder: Option<PathBuf>,
    pub region: Option<Region>,
    pub rulesets: Vec<Ruleset>,
}

/// Why there can't be an update yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Folder,
    Region,
    Ruleset,
    /// The address in the settings can't be used.
    Server,
}

impl Settings {
    pub fn choice(&self) -> Result<Choice, Missing> {
        let folder = self.folder.clone().ok_or(Missing::Folder)?;
        let region = self.region.ok_or(Missing::Region)?;
        if self.rulesets.is_empty() {
            return Err(Missing::Ruleset);
        }
        let server = Server::parse(self.server.as_deref().unwrap_or(SERVER)).ok_or(Missing::Server)?;
        Ok(Choice { server, folder, region, rulesets: self.rulesets.clone() })
    }
}

/// The player's own configuration folder.
pub fn configuration() -> Option<PathBuf> {
    let from = |name| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    if cfg!(windows) {
        from("APPDATA")
    } else {
        from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))
    }
}

const FILE: &str = "tray.json";

/// The folder with this program's settings.
pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(configuration: &Path) -> Self {
        Store { folder: configuration.join("importator") }
    }

    /// Settings that are missing or damaged count as a first start.
    pub fn load(&self) -> Settings {
        let text = fs::read(self.folder.join(FILE)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let text = serde_json::to_string_pretty(settings)? + "\n";
        fs::create_dir_all(&self.folder)?;
        let temporary = self.folder.join("tray.json.tmp");
        fs::write(&temporary, text)?;
        fs::rename(temporary, self.folder.join(FILE))
    }

    /// `None` when another copy of the program is running. The lock lasts as long as the file is open.
    pub fn lock(&self) -> io::Result<Option<File>> {
        fs::create_dir_all(&self.folder)?;
        let file = File::options().create(true).append(true).open(self.folder.join("tray.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_needs_every_choice() {
        let mut settings = Settings::default();
        assert_eq!(settings.choice(), Err(Missing::Folder));
        settings.folder = Some("/games/_forever_".into());
        assert_eq!(settings.choice(), Err(Missing::Region));
        settings.region = Some(Region::Us);
        assert_eq!(settings.choice(), Err(Missing::Ruleset));
        settings.rulesets = vec![Ruleset::PvP];
        let choice = settings.choice().unwrap();
        assert_eq!(choice.server, Server::parse(SERVER).unwrap());
        settings.server = Some("http://prices.example/".into());
        assert_eq!(settings.choice(), Err(Missing::Server));
        settings.server = Some("https://prices.example/".into());
        assert_eq!(settings.choice().unwrap().server, Server::parse("https://prices.example/").unwrap());
    }

    fn settings() -> Settings {
        Settings {
            server: None,
            folder: Some("/games/World of Warcraft/_forever_".into()),
            region: Some(Region::Us),
            rulesets: vec![Ruleset::PvP, Ruleset::RpPvP],
        }
    }

    #[test]
    fn settings_survive_a_restart() {
        let configuration = tempfile::tempdir().unwrap();
        let store = Store::new(&configuration.path().join("not there yet"));
        assert_eq!(store.load(), Settings::default());
        store.save(&settings()).unwrap();
        assert_eq!(store.load(), settings());
        store.save(&Settings { region: Some(Region::Eu), ..settings() }).unwrap();
        assert_eq!(Store::new(&configuration.path().join("not there yet")).load().region, Some(Region::Eu));
        assert_eq!(fs::read_dir(&store.folder).unwrap().count(), 1, "a temporary file is left");
    }

    #[test]
    fn settings_can_be_read_and_changed_by_hand() {
        let configuration = tempfile::tempdir().unwrap();
        let store = Store::new(configuration.path());
        store.save(&settings()).unwrap();
        let path = configuration.path().join("importator/tray.json");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"server\": null,\n"), "{text}");
        fs::write(&path, text.replace("null", "\"https://prices.example/\"")).unwrap();
        assert_eq!(store.load().server.unwrap(), "https://prices.example/");
        fs::write(&path, r#"{"region":"EU"}"#).unwrap();
        assert_eq!(store.load(), Settings { region: Some(Region::Eu), ..Settings::default() });
    }

    #[test]
    fn damaged_settings_count_as_a_first_start() {
        let configuration = tempfile::tempdir().unwrap();
        let store = Store::new(configuration.path());
        store.save(&settings()).unwrap();
        for damaged in ["", "{", "[]", r#"{"region":"XX"}"#, r#"{"rulesets":"PvP"}"#] {
            fs::write(configuration.path().join("importator/tray.json"), damaged).unwrap();
            assert_eq!(store.load(), Settings::default(), "{damaged}");
        }
        store.save(&settings()).unwrap();
        assert_eq!(store.load(), settings());
    }

    #[test]
    fn only_one_copy_runs_at_a_time() {
        let configuration = tempfile::tempdir().unwrap();
        let store = Store::new(configuration.path());
        let first = store.lock().unwrap();
        assert!(first.is_some());
        assert!(store.lock().unwrap().is_none());
        drop(first);
        // Other tests start programs, and a program that is just starting has a copy of every open
        // file for a moment.
        let free = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            store.lock().unwrap().is_some()
        });
        assert!(free);
    }
}
