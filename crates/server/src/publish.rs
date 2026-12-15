// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the published files so that anyone reading the folder always finds complete ones.

use crate::store::{Entry, KEEP_DAYS, Store};
use crate::{Market, Result};
use importator_format::{Current, FORMAT, History, Manifest, ManifestHouse, Price, SOURCE, day};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Today and the 27 days before it. This is less than the database keeps, because a replaced file
/// stays for another day and must not pass 30 days while it waits.
const PUBLISH_DAYS: u32 = 28;

/// How long a replaced file stays, for anyone still reading the old manifest.
const KEEP_REPLACED: u64 = 24 * 3600;

const MANIFEST: &str = "manifest.json";

/// Called between steps. Tests stop the run there; in normal use it does nothing.
pub type Checkpoint<'a> = &'a mut dyn FnMut() -> Result<()>;

/// Writes new files for every marked house, then the manifest, then clears the marks.
/// Returns the number of houses that were marked.
pub fn publish(store: &mut Store, folder: &Path, now: u64, checkpoint: Checkpoint) -> Result<usize> {
    if read_manifest(folder).is_none() {
        store.mark_all()?;
    }
    let marked = store.marked()?;
    if marked.is_empty() {
        return Ok(0);
    }

    let mut new = Vec::new();
    for market in marked {
        checkpoint()?;
        let Some((snapshot, current, history)) = build(store, market, day(now))? else {
            new.push((market, None));
            continue;
        };
        let home = format!("{}/{}", market.region.to_string().to_lowercase(), market.house.id);
        let current = NewFile::new(format!("{home}/current"), &current)?;
        let history = NewFile::new(format!("{home}/history"), &history)?;
        store.note_files(&[&current.path, &history.path], now)?;
        fs::create_dir_all(folder.join(&home))?;
        for file in [&current, &history] {
            checkpoint()?;
            let path = folder.join(&file.path);
            if !path.exists() {
                replace(&path, &file.bytes, checkpoint)?;
            }
        }
        sync_folder(&folder.join(&home))?;
        new.push((market, Some(Entry { snapshot, current: current.path, history: history.path })));
    }

    checkpoint()?;
    replace(&folder.join(MANIFEST), &manifest(store, &new)?, checkpoint)?;
    sync_folder(folder)?;
    checkpoint()?;
    store.finish(&new, now)?;
    Ok(new.len())
}

/// Deletes files that were replaced more than a day ago. After a break in the runs, some are too old
/// to wait that long. Never deletes a file the manifest names.
pub fn clean(store: &mut Store, folder: &Path, now: u64) -> Result<()> {
    if let Some(manifest) = read_manifest(folder) {
        let names = manifest.houses.iter().flat_map(|house| [house.current.as_str(), &house.history]);
        store.note_in_use(&names.collect::<Vec<_>>())?;
    }
    // A file's oldest data can be PUBLISH_DAYS - 1 days older than the file.
    let too_old = (day(now) + PUBLISH_DAYS).saturating_sub(KEEP_DAYS + 1);
    for name in store.replaced_files(now.saturating_sub(KEEP_REPLACED), too_old)? {
        let path = folder.join(&name);
        for path in [temporary(&path), path] {
            match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        store.forget_file(&name)?;
    }
    Ok(())
}

fn read_manifest(folder: &Path) -> Option<Manifest> {
    serde_json::from_slice(&fs::read(folder.join(MANIFEST)).ok()?).ok()
}

/// The contents of one house's files, or `None` when it has no prices recent enough to publish.
fn build(store: &Store, market: Market, today: u32) -> Result<Option<(u64, Current, History)>> {
    let from = (today + 1).saturating_sub(PUBLISH_DAYS);
    let Some(snapshot) = store.snapshot(market)? else { return Ok(None) };
    let file_day = day(snapshot);
    let (region, id) = (market.region, market.house.id);

    let mut seen_today = BTreeMap::new();
    let mut items: BTreeMap<u32, Vec<_>> = BTreeMap::new();
    for (day, item, daily) in store.daily(market, from)? {
        if day == file_day {
            seen_today.insert(item, daily);
        } else {
            let days = items.entry(item).or_default();
            days.resize((file_day - 1 - day) as usize, None); // the days it was not seen
            days.push(Some(daily));
        }
    }
    let history = History { format: FORMAT, region, id, day: file_day - 1, items };

    let prices = store.prices(market, from)?.into_iter().map(|(key, price, day)| {
        let today = if key.bonus.is_none() && day == file_day { seen_today.get(&key.item).copied() } else { None };
        (key, Price { price, day, today })
    });
    let current = Current { format: FORMAT, region, id, snapshot, day: file_day, items: prices.collect() };
    Ok(if current.items.is_empty() { None } else { Some((snapshot, current, history)) })
}

/// The new entries of these houses, and the old ones of every other house.
fn manifest(store: &Store, new: &[(Market, Option<Entry>)]) -> Result<Vec<u8>> {
    let is_new = |market: &Market| new.iter().any(|(m, _)| (m.region, m.house.id) == (market.region, market.house.id));
    let mut houses: Vec<_> = store.published()?.into_iter().filter(|(market, _)| !is_new(market)).collect();
    houses.extend(new.iter().filter_map(|(market, entry)| Some((*market, entry.clone()?))));
    houses.sort_by_key(|(market, _)| (market.region, market.house.id));
    let houses =
        houses.into_iter().map(|(Market { region, house }, Entry { snapshot, current, history })| ManifestHouse {
            region,
            id: house.id,
            ruleset: house.ruleset,
            faction: house.faction,
            snapshot,
            current,
            history,
        });
    Ok(serde_json::to_vec(&Manifest { format: FORMAT, source: SOURCE.into(), houses: houses.collect() })?)
}

struct NewFile {
    path: String,
    bytes: Vec<u8>,
}

impl NewFile {
    /// Named after its contents, so a published file never changes.
    fn new(prefix: String, contents: &impl serde::Serialize) -> Result<Self> {
        let bytes = serde_json::to_vec(contents)?;
        let hash: String = Sha256::digest(&bytes).iter().take(8).map(|byte| format!("{byte:02x}")).collect();
        Ok(NewFile { path: format!("{prefix}-{hash}.json"), bytes })
    }
}

fn temporary(path: &Path) -> PathBuf {
    path.with_extension("json.tmp")
}

/// Puts a complete file at `path`, or leaves whatever was there.
fn replace(path: &Path, bytes: &[u8], checkpoint: Checkpoint) -> Result<()> {
    let temporary = temporary(path);
    let mut file = File::create(&temporary)?;
    let (first, rest) = bytes.split_at(bytes.len() / 2);
    file.write_all(first)?;
    checkpoint()?;
    file.write_all(rest)?;
    file.sync_all()?;
    drop(file);
    checkpoint()?;
    fs::rename(temporary, path)?;
    Ok(())
}

/// Makes sure renamed files survive a power cut before anything refers to them.
fn sync_folder(folder: &Path) -> Result<()> {
    Ok(File::open(folder)?.sync_all()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reduce::Reduced;
    use crate::store::tests::{HOUR, market, midnight, offers};
    use crate::{Kind, Market, markets};
    use importator_format::{Current, Daily, History, Key, Manifest, Price, Region};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    struct Server {
        root: tempfile::TempDir,
        store: Store,
    }

    impl Server {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let store = Store::open(&root.path().join("prices.sqlite")).unwrap();
            Server { root, store }
        }
        fn folder(&self) -> PathBuf {
            self.root.path().join("public/v1")
        }
        fn save(&mut self, market: Market, kind: Kind, time: u64, list: &Reduced) {
            assert!(self.store.save(market, kind, time, list).unwrap());
        }
        /// What one run does after downloading.
        fn run(&mut self, now: u64) {
            let folder = self.folder();
            clean(&mut self.store, &folder, now).unwrap();
            self.store.expire(importator_format::day(now)).unwrap();
            publish(&mut self.store, &folder, now, &mut || Ok(())).unwrap();
            clean(&mut self.store, &folder, now).unwrap();
        }
        /// Every file, by its path below the folder.
        fn files(&self) -> BTreeMap<String, String> {
            fn walk(folder: &Path, root: &Path, found: &mut BTreeMap<String, String>) {
                for entry in fs::read_dir(folder).into_iter().flatten() {
                    let path = entry.unwrap().path();
                    if path.is_dir() {
                        walk(&path, root, found);
                    } else {
                        let name = path.strip_prefix(root).unwrap().to_str().unwrap().to_string();
                        found.insert(name, fs::read_to_string(&path).unwrap());
                    }
                }
            }
            let mut found = BTreeMap::new();
            walk(&self.folder(), &self.folder(), &mut found);
            found
        }
        fn manifest(&self) -> Manifest {
            serde_json::from_str(&self.files()["manifest.json"]).unwrap()
        }
        /// Reads a house the way the tray app will. Panics unless every file is there and complete.
        fn house(&self, region: Region, id: u32) -> Option<(Current, History)> {
            let files = self.files();
            let manifest = self.manifest();
            let house = manifest.houses.iter().find(|h| h.region == region && h.id == id)?;
            let current: Current = serde_json::from_str(&files[&house.current]).unwrap();
            let history: History = serde_json::from_str(&files[&house.history]).unwrap();
            assert_eq!((current.region, current.id, current.snapshot), (region, id, house.snapshot));
            assert_eq!((history.region, history.id, history.day + 1), (region, id, current.day));
            Some((current, history))
        }
        /// Panics if the database or any file has data from before `today` and the 29 days before it.
        fn check_ages(&self, today: u32) {
            let oldest = today - 29;
            assert!(self.store.oldest_day().unwrap().is_none_or(|found| found >= oldest), "database on day {today}");
            for (name, text) in self.files() {
                if name.contains("/current-") {
                    let file: Current = serde_json::from_str(&text).unwrap();
                    assert!(file.items.values().all(|price| price.day >= oldest), "{name} on day {today}");
                } else if name.contains("/history-") {
                    let file: History = serde_json::from_str(&text).unwrap();
                    let longest = file.items.values().map(Vec::len).max().unwrap_or(0) as u32;
                    assert!(longest == 0 || file.day + 1 - longest >= oldest, "{name} on day {today}");
                }
            }
        }
        fn check_every_house(&self) {
            for house in self.manifest().houses {
                self.house(house.region, house.id).unwrap();
            }
        }
    }

    /// Rebuilds an entry of the addon's data file: price, last seen day, history text.
    fn addon_entry((current, history): &(Current, History), key: &str) -> (u64, u32, String) {
        let key: Key = key.parse().unwrap();
        let Price { price, day, today } = current.items[&key];
        let mut days: Vec<Option<Daily>> = today.into_iter().map(Some).collect();
        if key.bonus.is_none() {
            let past = history.items.get(&key.item).cloned().unwrap_or_default();
            days.extend(past.into_iter().skip(if today.is_some() { 0 } else { (history.day - day) as usize }));
        }
        let text = |d: &Option<Daily>| d.map_or(String::new(), |d| format!("{},{},{}", d.low, d.high, d.quantity));
        (price, day, days.iter().map(text).collect::<Vec<_>>().join(";"))
    }

    #[test]
    fn the_addons_data_can_be_rebuilt_from_the_files() {
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        server.save(horde, Kind::Commodities, midnight(2537), &offers(&[("2589", 88, 420), ("19726", 51000, 3)]));
        server.save(horde, Kind::Commodities, midnight(2539), &offers(&[("2589", 90, 512)]));
        server.save(horde, Kind::Commodities, midnight(2539) + HOUR, &offers(&[("2589", 104, 100)]));
        server.save(horde, Kind::Commodities, midnight(2540), &offers(&[("2589", 95, 340)]));
        server.save(horde, Kind::Auctions, midnight(2540), &offers(&[("15231", 400, 2), ("15231:12721", 900, 1)]));
        server.run(midnight(2540) + HOUR);

        let house = server.house(Region::Us, 113).unwrap();
        assert_eq!(addon_entry(&house, "2589"), (95, 2540, "95,95,340;90,104,512;;88,88,420".into()));
        assert_eq!(addon_entry(&house, "19726"), (51000, 2537, "51000,51000,3".into()));
        assert_eq!(addon_entry(&house, "15231"), (400, 2540, "400,400,2".into()));
        assert_eq!(addon_entry(&house, "15231:12721"), (900, 2540, "".into()));
        assert_eq!(house.0.snapshot, midnight(2540));
    }

    #[test]
    fn the_manifest_lists_only_houses_with_prices() {
        let mut server = Server::new();
        server.save(market(Region::Us, 125), Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)]));
        server.save(market(Region::Eu, 110), Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)]));
        server.save(market(Region::Eu, 112), Kind::Auctions, midnight(2540), &offers(&[]));
        server.run(midnight(2540) + HOUR);
        let manifest = server.manifest();
        let names = manifest.houses.iter().map(|h| format!("{} {} {} {}", h.region, h.id, h.ruleset, h.faction));
        assert_eq!(names.collect::<Vec<_>>(), ["EU 110 PvP Alliance", "US 125 RP-PvP Blackwater"]);
        assert!(manifest.houses[1].current.starts_with("us/125/current-"));
        assert_eq!(server.files().len(), 5);
    }

    #[test]
    fn lists_from_either_side_of_midnight_are_both_kept() {
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        server.save(horde, Kind::Auctions, midnight(2540) - 1, &offers(&[("1", 5, 1)]));
        server.save(horde, Kind::Commodities, midnight(2540), &offers(&[("2", 6, 1)]));
        server.run(midnight(2540) + HOUR);
        let house = server.house(Region::Us, 113).unwrap();
        // The addon turns days into local ones by the snapshot's day, so the two have to agree.
        assert_eq!((house.0.snapshot, house.0.day), (midnight(2540), 2540));
        assert_eq!(addon_entry(&house, "1"), (5, 2539, "5,5,1".into()));
        assert_eq!(addon_entry(&house, "2"), (6, 2540, "6,6,1".into()));
    }

    #[test]
    fn nothing_is_rewritten_without_new_data() {
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        server.save(horde, Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)]));
        server.run(midnight(2540) + HOUR);
        let (files, written) =
            (server.files(), |s: &Server| fs::metadata(s.folder().join("manifest.json")).unwrap().modified().unwrap());
        let first = written(&server);
        server.run(midnight(2540) + 2 * HOUR);
        assert_eq!(server.files(), files);
        assert_eq!(written(&server), first);
    }

    #[test]
    fn replaced_files_stay_for_a_day_and_other_files_are_never_deleted() {
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        server.save(horde, Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)]));
        server.run(midnight(2540) + HOUR);
        let old = server.manifest().houses[0].current.clone();
        let foreign = ["us/113/notes.txt", "us/113/current-0123456789abcdef.json", "other.json"];
        for name in foreign {
            fs::write(server.folder().join(name), "{}").unwrap();
        }

        let replaced = midnight(2540) + 2 * HOUR;
        server.save(horde, Kind::Auctions, replaced, &offers(&[("1", 6, 1)]));
        server.run(replaced);
        assert_ne!(server.manifest().houses[0].current, old);
        server.run(replaced + 24 * HOUR - 1);
        assert!(server.files().contains_key(&old));
        server.run(replaced + 24 * HOUR);
        assert!(!server.files().contains_key(&old));
        for name in foreign {
            assert!(server.files().contains_key(name), "{name} was deleted");
        }
        server.check_every_house();
    }

    #[test]
    fn a_file_that_comes_back_into_use_is_not_deleted() {
        // A day passes without new data, so the same history is published again and again.
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        server.save(horde, Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)]));
        for hour in 0..24 * 5 {
            server.run(midnight(2540) + hour * HOUR);
            server.check_every_house();
        }
        assert_eq!(server.files().len(), 3);

        // Once it is replaced, it still stays for a day, although it was first written days ago.
        let old = server.manifest().houses[0].current.clone();
        let replaced = midnight(2545);
        server.save(horde, Kind::Auctions, replaced, &offers(&[("1", 6, 1)]));
        server.run(replaced);
        server.run(replaced + 23 * HOUR);
        assert!(server.files().contains_key(&old));
    }

    #[test]
    fn nothing_older_than_thirty_days_remains() {
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        for day in 2500..2540 {
            let key = (day - 2000).to_string();
            server.save(horde, Kind::Auctions, midnight(day), &offers(&[("1", u64::from(day), 1), (&key, 1, 1)]));
            server.run(midnight(day) + HOUR);
        }
        // From here on the API is unreachable, so every run only cleans up.
        for day in 2540..2580 {
            server.run(midnight(day));
            server.check_ages(day);
        }
        assert_eq!(server.manifest().houses, []);
        assert_eq!(server.files().len(), 1);
    }

    #[test]
    fn nothing_older_than_thirty_days_remains_after_a_break() {
        for days_off in 1..35 {
            let (mut server, horde) = (Server::new(), market(Region::Us, 113));
            for day in 2500..=2540 {
                server.save(horde, Kind::Auctions, midnight(day), &offers(&[("1", u64::from(day), 1)]));
            }
            server.run(midnight(2540) + HOUR);
            let before = server.manifest().houses[0].current.clone();
            server.save(horde, Kind::Auctions, midnight(2540) + 2 * HOUR, &offers(&[("1", 7, 1)]));
            server.run(midnight(2540 + days_off) + 2 * HOUR);
            assert_eq!(server.files().contains_key(&before), days_off <= 2, "after {days_off} days");
            server.check_ages(2540 + days_off);
            server.check_every_house();
        }
    }

    #[test]
    fn twenty_eight_days_are_published() {
        let (mut server, horde) = (Server::new(), market(Region::Us, 113));
        for day in 2500..=2540 {
            server.save(horde, Kind::Auctions, midnight(day), &offers(&[("1", u64::from(day), 1)]));
        }
        server.run(midnight(2540) + HOUR);
        let (current, history) = server.house(Region::Us, 113).unwrap();
        assert!(current.items[&Key::plain(1)].today.is_some());
        assert_eq!(history.items[&1].len(), 27);
    }

    #[test]
    fn a_deleted_folder_is_rebuilt() {
        let mut server = Server::new();
        for (region, id) in [(Region::Us, 113), (Region::Eu, 110)] {
            server.save(market(region, id), Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)]));
        }
        server.run(midnight(2540) + HOUR);
        let files = server.files();
        fs::remove_dir_all(server.folder()).unwrap();
        server.run(midnight(2540) + 2 * HOUR);
        assert_eq!(server.files(), files);
    }

    #[test]
    fn a_run_stopped_at_any_point_is_finished_by_the_next_one() {
        let prepared = || {
            let mut server = Server::new();
            for market in markets().filter(|m| [110, 113].contains(&m.house.id)) {
                server.save(market, Kind::Auctions, midnight(2539), &offers(&[("1", 5, 1), ("2", 8, 1)]));
            }
            // Already published on the new day, so only the two US houses need new files below.
            server.run(midnight(2540));
            for id in [110, 113] {
                server.save(market(Region::Us, id), Kind::Auctions, midnight(2540), &offers(&[("1", 6, 1)]));
            }
            server
        };
        let (stopped, finished, later) = (midnight(2540) + HOUR, midnight(2540) + 2 * HOUR, midnight(2541) + 3 * HOUR);
        let mut uninterrupted = prepared();
        uninterrupted.run(finished);
        assert_eq!(uninterrupted.manifest().houses.len(), 4, "the EU houses had nothing new but must stay listed");

        let mut stops = 0;
        loop {
            let mut server = prepared();
            let folder = server.folder();
            let mut left = stops;
            let result = publish(&mut server.store, &folder, stopped, &mut || {
                if left == 0 {
                    return Err("stopped".into());
                }
                left -= 1;
                Ok(())
            });
            server.check_every_house(); // whatever the manifest names now is there and complete
            if result.is_ok() {
                break;
            }
            // The program is started again and finds only what is on disk.
            server.store = Store::open(&server.root.path().join("prices.sqlite")).unwrap();
            server.run(finished);
            assert_eq!(server.manifest(), uninterrupted.manifest(), "stopped after {stops} steps");
            server.check_every_house();
            stops += 1;
        }
        assert!(stops >= 10, "only {stops} places to stop");

        // Files named by the manifest stay for a day after they are replaced, even when the run that
        // wrote that manifest never finished and the next one comes much later.
        for stop in 0..stops {
            let mut server = prepared();
            let (folder, mut left) = (server.folder(), stop);
            let stopped = publish(&mut server.store, &folder, stopped, &mut || {
                left -= 1;
                if left < 0 { Err("stopped".into()) } else { Ok(()) }
            });
            assert!(stopped.is_err());
            let before = server.manifest();
            for market in markets().filter(|m| [110, 113].contains(&m.house.id)) {
                server.save(market, Kind::Auctions, later, &offers(&[("1", 9, 1)]));
            }
            server.run(later);
            for house in before.houses {
                for name in [house.current, house.history] {
                    assert!(server.files().contains_key(&name), "stopped after {stop} steps: {name} is gone");
                }
            }
        }

        // Nothing a stopped run left behind survives the clean-up, even when newer data replaced its files.
        for stop in 0..stops {
            let mut server = prepared();
            let (folder, mut left) = (server.folder(), stop);
            let stopped = publish(&mut server.store, &folder, stopped, &mut || {
                left -= 1;
                if left < 0 { Err("stopped".into()) } else { Ok(()) }
            });
            assert!(stopped.is_err());
            server.save(market(Region::Us, 113), Kind::Auctions, finished, &offers(&[("1", 7, 1)]));
            server.run(finished);
            server.run(later);
            server.check_every_house();
            assert_eq!(server.files().len(), 1 + 2 * 4, "stopped after {stop} steps: {:?}", server.files().keys());
        }
    }
}
