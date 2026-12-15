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

/// How far a list's time may be ahead of this computer's clock, in seconds.
const MAX_CLOCK_DIFFERENCE: u64 = 3600;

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
    let public = config.data.join("public/v1");
    fs::create_dir_all(&public)?;
    publish::clean(&mut store, &public, now)?; // first, because a full disk could stop everything else
    store.expire(day(now))?;

    let collector = Collector {
        api: Api::new(config),
        store: &mut store,
        suffixes: Suffixes::load(),
        unknown: BTreeSet::new(),
        now,
        summary: Summary::default(),
        log,
    };
    let mut summary = collector.collect()?;

    summary.updated = publish::publish(&mut store, &public, now, &mut || Ok(()))?;
    publish::clean(&mut store, &public, now)?;
    summary.time = started.elapsed();
    log(&summary.to_string());
    Ok(Some(summary))
}

/// Downloads and saves every list that changed.
struct Collector<'a> {
    api: Api<'a>,
    store: &'a mut Store,
    suffixes: Suffixes,
    unknown: BTreeSet<u32>,
    now: u64,
    summary: Summary,
    log: &'a mut dyn FnMut(&str),
}

impl Collector<'_> {
    /// Only problems with the database are errors. Failed downloads are logged, and count as failed
    /// in the summary.
    fn collect(mut self) -> Result<Summary> {
        self.summary.failed = markets().count() * 2;
        if let Err(problem) = self.api.login() {
            (self.log)(&format!("could not log in to Blizzard's API: {problem}"));
        } else {
            for region in [Region::Eu, Region::Us] {
                match self.region(region) {
                    Ok(()) => {}
                    Err(Failure::OutOfTime) => (self.log)(&format!("{region}: out of time for this run")),
                    Err(Failure::One(problem) | Failure::Refused(problem)) => {
                        (self.log)(&format!("{region}: {problem}, so nothing more is downloaded in this run"));
                        break;
                    }
                    Err(Failure::Database(problem)) => return Err(problem),
                }
            }
        }
        if !self.unknown.is_empty() {
            let ids = self.unknown.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
            (self.log)(&format!("unknown bonus IDs, run tools/update_suffixes.py: {ids}"));
        }
        self.summary.requests = self.api.requests;
        Ok(self.summary)
    }

    fn region(&mut self, region: Region) -> std::result::Result<(), Failure> {
        self.api.start_region();
        match self.api.houses(region) {
            Ok(ids) => {
                for id in ids.into_iter().filter(|id| HOUSES.iter().all(|house| house.id != *id)) {
                    (self.log)(&format!("{region} has an auction house this program does not know: {id}"));
                }
            }
            // The list of houses is only a check.
            Err(Failure::One(problem)) => (self.log)(&format!("{region}: could not get the houses: {problem}")),
            Err(failure) => return Err(failure),
        }
        for market in markets().filter(|market| market.region == region) {
            let mut snapshot = None;
            for kind in [Kind::Auctions, Kind::Commodities] {
                match self.list(market, kind) {
                    Ok(new) => {
                        self.summary.checked += 1;
                        self.summary.failed -= 1;
                        self.summary.new += usize::from(new.is_some());
                        snapshot = snapshot.max(new);
                    }
                    Err(Failure::One(problem)) => {
                        (self.log)(&format!("{market}: could not get the {kind}: {problem}"));
                    }
                    Err(failure) => return Err(failure),
                }
            }
            if let Some(modified) = snapshot {
                let time = httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(modified));
                let age = self.now.saturating_sub(modified) / 60;
                (self.log)(&format!("{market}: new snapshot from {time}, {age} minutes old"));
            }
        }
        Ok(())
    }

    /// Brings one list up to date. Returns its time if there was a new one.
    fn list(&mut self, market: Market, kind: Kind) -> std::result::Result<Option<u64>, Failure> {
        let last = self.store.modified(market, kind).map_err(Failure::Database)?;
        let List::New { modified, body } = self.api.list(market, kind, last)? else { return Ok(None) };
        // Accepting a time far ahead would make every real list until then look old.
        if modified > self.now + MAX_CLOCK_DIFFERENCE {
            return Err(Failure::One("its time is in the future. Is this computer's clock right?".into()));
        }
        let expired = day(modified) + store::KEEP_DAYS <= day(self.now);
        if expired || last.is_some_and(|last| modified <= last) {
            return Ok(None);
        }
        let list = reduce::reduce(body, &self.suffixes).map_err(|problem| Failure::One(problem.to_string()))?;
        self.store.save(market, kind, modified, &list).map_err(Failure::Database)?;
        self.unknown.extend(list.unknown);
        Ok(Some(modified))
    }
}
