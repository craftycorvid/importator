// SPDX-License-Identifier: GPL-3.0-or-later
//! Collects WoW: Forever auction prices and publishes them as small files.

pub mod api;
pub mod publish;
pub mod reduce;
pub mod store;
pub mod suffixes;

use api::{Api, Failure, List};
use importator_format::{HOUSES, House, Region, day};
use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};
use store::Store;
use suffixes::Suffixes;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// One auction house in one region.
#[derive(Clone, Copy, Debug)]
pub struct Market {
    pub region: Region,
    pub house: House,
}

impl fmt::Display for Market {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {} {} {}", self.region, self.house.id, self.house.ruleset, self.house.faction)
    }
}

pub fn markets() -> impl Iterator<Item = Market> {
    [Region::Eu, Region::Us]
        .into_iter()
        .flat_map(|region| HOUSES.into_iter().map(move |house| Market { region, house }))
}

/// Blizzard serves each house as two separate lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Auctions,
    Commodities,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Kind::Auctions => "auctions",
            Kind::Commodities => "commodities",
        })
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Holds the database, the lock and the `public` folder.
    pub data: PathBuf,
    pub key: Key,
    pub endpoints: Endpoints,
    /// The longest one request may take.
    pub timeout: Duration,
    /// The longest all downloads of a run may take. What arrived by then is still published.
    pub download_time: Duration,
}

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub login: String,
    pub eu: String,
    pub us: String,
}

impl Endpoints {
    pub fn blizzard() -> Self {
        Endpoints {
            login: "https://oauth.battle.net/token".into(),
            eu: "https://eu.api.blizzard.com".into(),
            us: "https://us.api.blizzard.com".into(),
        }
    }
}

/// The Blizzard API client's ID and secret.
#[derive(Clone)]
pub struct Key {
    pub id: String,
    pub secret: String,
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Key(hidden)")
    }
}

impl Key {
    /// Reads `BLIZZARD_CLIENT_ID=...` and `BLIZZARD_CLIENT_SECRET=...` from a file.
    pub fn read(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let value = |name: &str| -> Result<String> {
            let mut values = text.lines().filter_map(|line| line.trim().strip_prefix(name)?.strip_prefix('='));
            let value = values.next_back().unwrap_or_default().trim().trim_matches(['"', '\'']);
            if value.is_empty() {
                Err(format!("{name} is missing in {}", path.display()).into())
            } else {
                Ok(value.into())
            }
        };
        Ok(Key { id: value("BLIZZARD_CLIENT_ID")?, secret: value("BLIZZARD_CLIENT_SECRET")? })
    }
}

/// What one run did.
#[derive(Debug, Default)]
pub struct Summary {
    /// Lists that were up to date or could be updated.
    pub checked: usize,
    pub new: usize,
    /// Lists that could not be checked.
    pub failed: usize,
    pub requests: u32,
    /// Houses with new files.
    pub updated: usize,
    pub time: Duration,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Summary { checked, new, failed, requests, updated, time } = self;
        write!(
            f,
            "checked {checked} lists, {new} new, {failed} failed, {requests} requests, {updated} houses updated, {:.1} s",
            time.as_secs_f32()
        )
    }
}

/// One complete pass: delete what has expired, download what changed, and publish it.
/// Returns `None` when another run is active. `now` is a Unix time.
pub fn run(config: &Config, now: u64, log: &mut dyn FnMut(&str)) -> Result<Option<Summary>> {
    let started = Instant::now();
    fs::create_dir_all(&config.data)?;
    let lock = File::create(config.data.join("lock"))?; // held until the end of this function
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            log("another run is active, so this one does nothing");
            return Ok(None);
        }
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }

    let mut store = Store::open(&config.data.join("prices.sqlite"))?;
    store.expire(day(now))?;

    let mut summary = Summary::default();
    let mut api = Api::new(config);
    collect(&mut api, &mut store, now, &mut summary, log)?;
    summary.requests = api.requests;
    summary.failed = markets().count() * 2 - summary.checked;

    let public = config.data.join("public/v1");
    fs::create_dir_all(&public)?;
    summary.updated = publish::publish(&mut store, &public, now, &mut || Ok(()))?;
    publish::clean(&mut store, &public, now)?;
    summary.time = started.elapsed();
    log(&summary.to_string());
    Ok(Some(summary))
}

/// Downloads and saves every list that changed. Only problems with the database are errors;
/// failed downloads are logged and left out of `summary.checked`.
fn collect(api: &mut Api, store: &mut Store, now: u64, summary: &mut Summary, log: &mut dyn FnMut(&str)) -> Result<()> {
    if let Err(problem) = api.login() {
        log(&format!("could not log in to Blizzard's API: {problem}"));
        return Ok(());
    }
    for region in [Region::Eu, Region::Us] {
        match api.houses(region) {
            Ok(ids) => {
                for id in ids.into_iter().filter(|id| HOUSES.iter().all(|house| house.id != *id)) {
                    log(&format!("{region} has an auction house this program does not know: {id}"));
                }
            }
            Err(Failure::One(problem)) => log(&format!("{region}: could not get the list of houses: {problem}")),
            Err(Failure::Stop(problem)) => {
                log(&format!("{region}: could not get the list of houses: {problem}. Stopping the downloads."));
                return Ok(());
            }
        }
    }

    let suffixes = Suffixes::load();
    let mut unknown = BTreeSet::new();
    'markets: for market in markets() {
        let mut snapshot = None;
        for kind in [Kind::Auctions, Kind::Commodities] {
            let last = store.modified(market, kind)?;
            let (modified, body) = match api.list(market, kind, last) {
                Ok(List::New { modified, body }) => (modified, body),
                Ok(List::Unchanged) => {
                    summary.checked += 1;
                    continue;
                }
                Err(Failure::One(problem)) => {
                    log(&format!("{market}: could not get the {kind}: {problem}"));
                    continue;
                }
                Err(Failure::Stop(problem)) => {
                    log(&format!("{market}: could not get the {kind}: {problem}. Stopping the downloads."));
                    break 'markets;
                }
            };
            let expired = day(modified) + store::KEEP_DAYS <= day(now);
            if expired || last.is_some_and(|last| modified <= last) {
                summary.checked += 1;
                continue;
            }
            match reduce::reduce(body, &suffixes) {
                Ok(list) => {
                    store.save(market, kind, modified, &list)?;
                    unknown.extend(list.unknown);
                    snapshot = Some(modified);
                    summary.checked += 1;
                    summary.new += 1;
                }
                Err(problem) => log(&format!("{market}: could not get the {kind}: {problem}")),
            }
        }
        if let Some(modified) = snapshot {
            let time = httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(modified));
            let age = now.saturating_sub(modified) / 60;
            log(&format!("{market}: new snapshot from {time}, {age} minutes old"));
        }
    }
    if !unknown.is_empty() {
        let ids = unknown.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        log(&format!("unknown bonus IDs, run tools/update_suffixes.py: {ids}"));
    }
    Ok(())
}
