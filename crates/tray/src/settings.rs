// SPDX-License-Identifier: GPL-3.0-or-later
//! What the player chose.

use crate::update::{Choice, Server};
use importator_format::{Region, Ruleset};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
}
