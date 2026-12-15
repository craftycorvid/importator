// SPDX-License-Identifier: GPL-3.0-or-later

use importer_server::{Config, Endpoints, Key, Result, run};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HELP: &str = "\
Collects WoW: Forever auction prices and publishes them as small files.
Does one pass and exits, so start it from a timer. See deploy/README.md.

Usage: importer-server [--data <folder>] [--key <file>]

  --data <folder>  the database and the public folder  [~/.local/share/importator]
  --key <file>     the Blizzard API client's ID and secret  [~/.config/importator/blizzard.env]

Exits with 0 if every auction house could be checked, 1 if not, and 2 if it could not start.
";

/// Returns `None` when only the help was asked for.
fn config() -> Result<Option<Config>> {
    let home = || std::env::home_dir().ok_or("the home folder is unknown, so use --data and --key");
    let (mut data, mut key) = (None, None);
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        let option = match argument.to_str() {
            Some("--help" | "-h") => return Ok(None),
            Some("--data") => &mut data,
            Some("--key") => &mut key,
            _ => return Err(format!("unknown option {argument:?}, see --help").into()),
        };
        let value = arguments.next().ok_or_else(|| format!("{argument:?} needs a value, see --help"))?;
        *option = Some(PathBuf::from(value));
    }
    let data = data.map_or_else(|| home().map(|home| home.join(".local/share/importator")), Ok)?;
    let key = key.map_or_else(|| home().map(|home| home.join(".config/importator/blizzard.env")), Ok)?;
    Ok(Some(Config {
        data,
        key: Key::read(&key)?,
        endpoints: Endpoints::blizzard(),
        timeout: Duration::from_secs(30),
        download_time: Duration::from_secs(150),
    }))
}

fn main() -> ExitCode {
    let config = match config() {
        Ok(Some(config)) => config,
        Ok(None) => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::from(2);
        }
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("the clock is set before 1970").as_secs();
    match run(&config, now, &mut |line| eprintln!("{line}")) {
        Ok(Some(summary)) if summary.failed > 0 => ExitCode::FAILURE,
        Ok(_) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("stopped: {problem}");
            ExitCode::FAILURE
        }
    }
}
