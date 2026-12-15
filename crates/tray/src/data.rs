// SPDX-License-Identifier: GPL-3.0-or-later
//! The text of `Data.lua`. Everything in it is a number or a name from this program.

use importator_format::{Current, Daily, History, Key, ManifestHouse, Price, Region, SOURCE, day};
use std::fmt::Write;
use std::sync::Arc;

/// Today and the 20 days before it, like Auctionator shows by default.
const DAYS: u32 = 21;

/// The published prices of one house.
#[derive(Debug)]
pub struct HouseData {
    pub house: ManifestHouse,
    pub current: Arc<Current>,
    pub history: Arc<History>,
}

/// What a data file on disk says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    /// When the file was written, as a Unix time.
    pub at: u64,
    /// The oldest snapshot of any house in it. An emptied file has none.
    pub snapshot: Option<u64>,
}

/// The complete file. Without houses, it is one that the addon ignores.
pub fn render(region: Region, houses: &[&HouseData], now: u64) -> String {
    let mut text = format!("-- Prices: {SOURCE}. Written by importer-tray, which replaces this file.\n");
    writeln!(text, "{FILE_START}{region}{FILE_WRITTEN}{now}{FILE_HOUSES}").unwrap();
    for HouseData { house, current, history } in houses {
        // Counting from the file's day keeps the limit when this computer's clock runs behind.
        let oldest = (day(now).max(current.day) + 1).saturating_sub(DAYS);
        let mut items = current.items.iter().filter(|(_, price)| price.day >= oldest).peekable();
        if items.peek().is_none() {
            continue;
        }
        let (id, ruleset, faction, snapshot) = (house.id, house.ruleset, house.faction, current.snapshot);
        writeln!(
            text,
            "{HOUSE_START}{id}, ruleset = \"{ruleset}\", faction = \"{faction}\"{HOUSE_SNAPSHOT}{snapshot}{HOUSE_ITEMS}"
        )
        .unwrap();
        for (key, price) in items {
            match key.bonus {
                None => write!(text, "[{key}]=").unwrap(),
                Some(_) => write!(text, "[\"{key}\"]=").unwrap(),
            }
            write!(text, "{{{},{}", price.price, price.day).unwrap();
            let days = daily(key, price, history, oldest);
            for (n, entry) in days.iter().enumerate() {
                text.push_str(if n == 0 { ",\"" } else { ";" });
                if let Some(Daily { low, high, quantity }) = entry {
                    write!(text, "{low},{high},{quantity}").unwrap();
                }
            }
            text.push_str(if days.is_empty() { "},\n" } else { "\"},\n" });
        }
        text.push_str("} end },\n");
    }
    text.push_str(FILE_END);
    text
}

const FILE_START: &str = "IMPORTATOR_DATA = { format = 1, region = \"";
const FILE_WRITTEN: &str = "\", written = ";
const FILE_HOUSES: &str = ", houses = {";
const FILE_END: &str = "} }\n";
const HOUSE_START: &str = "{ id = ";
const HOUSE_SNAPSHOT: &str = ", snapshot = ";
const HOUSE_ITEMS: &str = ", items = function() return {";

/// An item's days, newest first, starting on the day it was last seen. Empty if that day is missing.
fn daily(key: &Key, price: &Price, history: &History, oldest: u32) -> Vec<Option<Daily>> {
    let past = match history.items.get(&key.item) {
        Some(days) if key.bonus.is_none() => days.as_slice(),
        _ => &[],
    };
    let past = match (price.today, history.day.checked_sub(price.day)) {
        (Some(_), _) => past,
        (None, Some(newer)) => past.get(newer as usize..).unwrap_or_default(),
        (None, None) => &[],
    };
    let count = (price.day - oldest + 1) as usize;
    let mut days: Vec<_> = price.today.map(Some).into_iter().chain(past.iter().copied()).take(count).collect();
    while let Some(None) = days.last() {
        days.pop();
    }
    if let Some(None) = days.first() {
        days.clear();
    }
    days
}

/// Reads a file made by `render`. `None` for anything else.
pub fn read_back(text: &str) -> Option<Written> {
    if !text.ends_with(&format!("\n{FILE_END}")) {
        return None;
    }
    let mut lines = text.lines().skip(1);
    let (region, rest) = lines.next()?.strip_prefix(FILE_START)?.split_once(FILE_WRITTEN)?;
    if !["EU", "US"].contains(&region) {
        return None;
    }
    let at = rest.strip_suffix(FILE_HOUSES)?.parse().ok()?;
    let mut snapshot: Option<u64> = None;
    for house in lines.filter(|line| line.starts_with(HOUSE_START)) {
        let (_, time) = house.strip_suffix(HOUSE_ITEMS)?.split_once(HOUSE_SNAPSHOT)?;
        let time = time.parse().ok()?;
        snapshot = Some(snapshot.map_or(time, |oldest| oldest.min(time)));
    }
    Some(Written { at, snapshot })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use importator_format::{Daily, FORMAT, Faction, Key, Manifest, Price, Ruleset};
    use std::collections::BTreeMap;
    use std::path::Path;

    /// Noon on day 2540, half an hour after the reference files' snapshot.
    pub const NOW: u64 = 1_797_336_000;
    const DAY: u64 = 86_400;

    pub fn reference(name: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference").join(name)).unwrap()
    }

    fn reference_houses() -> Vec<HouseData> {
        let manifest: Manifest = serde_json::from_str(&reference("manifest.json")).unwrap();
        let read = |house: ManifestHouse| HouseData {
            current: Arc::new(serde_json::from_str(&reference(&house.current)).unwrap()),
            history: Arc::new(serde_json::from_str(&reference(&house.history)).unwrap()),
            house,
        };
        manifest.houses.into_iter().map(read).collect()
    }

    fn us_pvp(houses: &[HouseData]) -> Vec<&HouseData> {
        houses.iter().filter(|h| h.house.region == Region::Us && h.house.ruleset == Ruleset::PvP).collect()
    }

    /// One house with these items, on day 2540.
    fn house(items: &[(&str, Price)], history: &[(u32, Vec<Option<Daily>>)]) -> HouseData {
        let snapshot = NOW - 1800;
        let (region, id, ruleset, faction) = (Region::Us, 113, Ruleset::PvP, Faction::Horde);
        let (current, past) = (String::new(), String::new());
        HouseData {
            house: ManifestHouse { region, id, ruleset, faction, snapshot, current, history: past },
            current: Arc::new(Current {
                format: FORMAT,
                region,
                id,
                snapshot,
                day: 2540,
                items: items.iter().map(|(key, price)| (key.parse().unwrap(), *price)).collect(),
            }),
            history: Arc::new(History {
                format: FORMAT,
                region,
                id,
                day: 2539,
                items: history.iter().cloned().collect(),
            }),
        }
    }

    const fn seen(low: u64) -> Option<Daily> {
        Some(Daily { low, high: low, quantity: 1 })
    }

    /// The lines between a house's first and last one.
    fn rows(house: &HouseData, now: u64) -> Vec<String> {
        let text = render(Region::Us, &[house], now);
        text.lines().filter(|line| line.starts_with('[')).map(String::from).collect()
    }

    #[test]
    fn the_reference_files_give_the_reference_data() {
        let houses = reference_houses();
        assert_eq!(render(Region::Us, &us_pvp(&houses), NOW), reference("Data.lua"));
    }

    #[test]
    fn an_item_without_a_usable_history_still_has_its_price() {
        let price = |day, today| Price { price: 9, day, today };
        let house = house(
            &[
                ("1", price(2539, None)),
                ("2", price(2538, None)),
                ("3", price(2540, None)),
                ("4", price(2540, seen(9))),
            ],
            &[(2, vec![seen(5)]), (3, vec![seen(5)])],
        );
        assert_eq!(rows(&house, NOW), ["[1]={9,2539},", "[2]={9,2538},", "[3]={9,2540},", "[4]={9,2540,\"9,9,1\"},"],);
    }

    #[test]
    fn twenty_one_days_are_kept() {
        let every_day = vec![seen(5); 27];
        let house = house(&[("1", Price { price: 5, day: 2540, today: seen(5) })], &[(1, every_day)]);
        let days = |now| rows(&house, now).first().map_or(0, |row| row.matches("5,5,1").count());
        assert_eq!(days(NOW), 21);
        assert_eq!(days(NOW + DAY), 20);
        assert_eq!(days(NOW + 20 * DAY), 1);
        assert_eq!(days(NOW + 21 * DAY), 0);
        assert_eq!(days(NOW - DAY), 21, "a clock that runs behind must not keep more");
    }

    #[test]
    fn days_without_a_price_at_the_end_are_left_out() {
        let mut history = vec![seen(5), None];
        history.resize(25, None);
        history.push(seen(6));
        let house = house(&[("1", Price { price: 5, day: 2540, today: seen(5) })], &[(1, history)]);
        assert_eq!(rows(&house, NOW), ["[1]={5,2540,\"5,5,1;5,5,1\"},"]);
    }

    #[test]
    fn a_house_without_recent_prices_is_left_out() {
        let old = house(&[("1", Price { price: 5, day: 2519, today: None })], &[]);
        assert_eq!(render(Region::Us, &[&old], NOW), render(Region::Us, &[], NOW));
    }

    #[test]
    fn a_file_says_when_it_was_written_and_how_old_its_prices_are() {
        let mut houses = reference_houses();
        for (n, house) in houses.iter_mut().enumerate() {
            Arc::make_mut(&mut house.current).snapshot -= [0, 50, 0, 100, 70][n];
        }
        let text = render(Region::Us, &us_pvp(&houses), NOW);
        assert_eq!(read_back(&text), Some(Written { at: NOW, snapshot: Some(1_797_334_100) }));
        assert_eq!(read_back(&render(Region::Eu, &[], NOW)), Some(Written { at: NOW, snapshot: None }));
    }

    #[test]
    fn a_file_from_somewhere_else_is_not_read() {
        let text = reference("Data.lua");
        for other in [
            "",
            "IMPORTATOR_DATA = {}",
            &text[..text.len() / 2],
            &text.replace("written = 17", "written = x17"),
            &text.replace("written = 17", "written = 99999999999999999999"),
            &text.replacen("snapshot = ", "snapshot = -", 1),
        ] {
            assert_eq!(read_back(other), None, "read {:?}", &other[..other.len().min(200)]);
        }
    }

    #[test]
    fn suffixes_are_written_as_text_and_plain_items_as_numbers() {
        let items = BTreeMap::from([(Key::plain(5), 1), (Key::suffixed(5, 6), 2)]);
        let items: Vec<_> =
            items.iter().map(|(key, n)| (key.to_string(), Price { price: *n, day: 2540, today: None })).collect();
        let items: Vec<_> = items.iter().map(|(key, price)| (key.as_str(), *price)).collect();
        assert_eq!(rows(&house(&items, &[]), NOW), ["[5]={1,2540},", "[\"5:6\"]={2,2540},"]);
    }
}
