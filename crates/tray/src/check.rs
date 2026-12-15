// SPDX-License-Identifier: GPL-3.0-or-later
//! Decides whether something from the server may be used. The server is not trusted: whatever passes
//! here ends up in a file that the game runs.

use crate::data::HouseData;
use importator_format::{Current, Daily, FORMAT, FileKind, History, Manifest, ManifestHouse, day};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::HashSet;

/// The largest downloads that are read.
pub const MANIFEST_SIZE: u64 = 1_000_000;
pub const FILE_SIZE: u64 = 30_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Made for a newer version of this program.
    TooNew,
    /// Dated after today, so this computer's clock is probably wrong.
    Future,
    /// Anything else. Says which rule was broken, and never quotes the server.
    Bad(&'static str),
}

/// Reads the format on its own first, because everything else may look different in a newer one.
fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refused> {
    #[derive(Deserialize)]
    struct Version {
        format: u32,
    }
    let unreadable = |_| Refused::Bad("a file is damaged");
    match serde_json::from_slice::<Version>(bytes).map_err(unreadable)?.format {
        FORMAT => serde_json::from_slice(bytes).map_err(unreadable),
        newer if newer > FORMAT => Err(Refused::TooNew),
        _ => Err(Refused::Bad("a file has an unknown format")),
    }
}

fn require(condition: bool, rule: &'static str) -> Result<(), Refused> {
    if condition { Ok(()) } else { Err(Refused::Bad(rule)) }
}

pub fn manifest(bytes: &[u8]) -> Result<Manifest, Refused> {
    let manifest: Manifest = read(bytes)?;
    for (n, house) in manifest.houses.iter().enumerate() {
        let is_path = |kind: FileKind, path| kind.is_path(house.region, house.id, path);
        let paths = is_path(FileKind::Current, &house.current) && is_path(FileKind::History, &house.history);
        require(paths, "a file name is wrong")?;
        let same = |other: &ManifestHouse| {
            other.region == house.region
                && (other.id == house.id || (other.ruleset, other.faction) == (house.ruleset, house.faction))
        };
        require(!manifest.houses[..n].iter().any(same), "a house is listed twice")?;
    }
    Ok(manifest)
}

pub fn current(bytes: &[u8], house: &ManifestHouse, now: u64) -> Result<Current, Refused> {
    require(FileKind::Current.path(house.region, house.id, bytes) == house.current, "a file doesn't match its name")?;
    let file: Current = read(bytes)?;
    require((file.region, file.id) == (house.region, house.id), "a file is for another house")?;
    require(file.snapshot == house.snapshot && file.day == day(file.snapshot), "a file is from another time")?;
    // A day of room, for a clock that is a little late.
    if file.day > day(now) + 1 {
        return Err(Refused::Future);
    }
    for (key, price) in &file.items {
        require(is_number(price.price), "a price is impossible")?;
        require(price.day <= file.day, "a price is from a later day")?;
        if let Some(today) = &price.today {
            require(key.bonus.is_none() && price.day == file.day, "a price has the wrong kind of day")?;
            require(is_daily(today), "a day's prices are impossible")?;
        }
    }
    Ok(file)
}

pub fn history(bytes: &[u8], house: &ManifestHouse) -> Result<History, Refused> {
    require(FileKind::History.path(house.region, house.id, bytes) == house.history, "a file doesn't match its name")?;
    let file: History = read(bytes)?;
    require((file.region, file.id) == (house.region, house.id), "a file is for another house")?;
    require(!file.items.contains_key(&0), "an item is impossible")?;
    require(file.items.values().flatten().flatten().all(is_daily), "a day's prices are impossible")?;
    Ok(file)
}

/// Whether the two files of a house belong together and fit into the game.
pub fn pair(house: &HouseData) -> Result<(), Refused> {
    let HouseData { current, history, .. } = house;
    require(history.day + 1 == current.day, "a house's files are from different days")?;
    // Every key, price, day and history text is one value. Equal ones count once.
    let prices: HashSet<u64> = current.items.values().map(|price| price.price).collect();
    let days: HashSet<u32> = current.items.values().map(|price| price.day).collect();
    let histories = current.items.keys().filter(|key| key.bonus.is_none()).count();
    let values = current.items.len() + prices.len() + days.len() + histories;
    require(values <= MAX_VALUES, "a house has too many items")
}

/// What one Lua 5.1 function can hold is 2^18 different values.
const MAX_VALUES: usize = 262_000;

/// Lua keeps numbers as doubles, which are exact up to here.
const MAX_NUMBER: u64 = 1 << 53;

fn is_number(n: u64) -> bool {
    (1..=MAX_NUMBER).contains(&n)
}

fn is_daily(daily: &Daily) -> bool {
    is_number(daily.low) && daily.low <= daily.high && is_number(daily.high) && is_number(daily.quantity)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::data::render;
    use crate::data::tests::{NOW, reference};
    use importator_format::{Region, Ruleset};
    use regex_lite::Regex;
    use std::collections::HashMap;

    /// Published files by their path, as the server would send them.
    #[derive(Clone)]
    pub struct Site(pub HashMap<String, Vec<u8>>);

    impl Site {
        pub fn reference() -> Self {
            let manifest = reference("manifest.json");
            let mut files = HashMap::new();
            for house in serde_json::from_str::<Manifest>(&manifest).unwrap().houses {
                for path in [house.current, house.history] {
                    files.insert(path.clone(), reference(&path).into_bytes());
                }
            }
            files.insert("manifest.json".into(), manifest.into_bytes());
            Site(files)
        }

        pub fn manifest(&self) -> Manifest {
            serde_json::from_slice(&self.0["manifest.json"]).unwrap()
        }

        /// The path of one of a US house's files.
        pub fn path(&self, id: u32, kind: FileKind) -> String {
            let house = self.manifest().houses.into_iter().find(|h| h.region == Region::Us && h.id == id).unwrap();
            if kind == FileKind::Current { house.current } else { house.history }
        }

        /// Changes a file of US house 113 and gives it the name that goes with its new contents.
        pub fn change(&mut self, kind: FileKind, change: impl FnOnce(Vec<u8>) -> Vec<u8>) {
            let old = self.path(113, kind);
            let contents = change(self.0.remove(&old).unwrap());
            let new = kind.path(Region::Us, 113, &contents);
            self.0.insert(new.clone(), contents);
            self.change_text("manifest.json", &old, &new);
        }

        pub fn change_text(&mut self, path: &str, from: &str, to: &str) {
            let text = String::from_utf8(self.0[path].clone()).unwrap();
            assert!(text.contains(from), "{from:?} is not in {path}");
            self.0.insert(path.into(), text.replacen(from, to, 1).into_bytes());
        }

        /// What an update does with these files, apart from downloading them.
        fn accept(&self) -> Result<Vec<HouseData>, Refused> {
            let manifest = manifest(&self.0["manifest.json"])?;
            let chosen = manifest.houses.into_iter().filter(|h| h.region == Region::Us && h.ruleset == Ruleset::PvP);
            let read = |house: ManifestHouse| {
                let file = |path| self.0.get(path).ok_or(Refused::Bad("missing"));
                let data = HouseData {
                    current: current(file(&house.current)?, &house, NOW)?.into(),
                    history: history(file(&house.history)?, &house)?.into(),
                    house,
                };
                pair(&data)?;
                Ok(data)
            };
            chosen.map(read).collect()
        }
    }

    fn refused(what: &str, change: impl FnOnce(&mut Site)) {
        let mut site = Site::reference();
        change(&mut site);
        assert!(site.accept().is_err(), "accepted {what}");
    }

    /// Replaces text in a file of US house 113, keeping its name right.
    fn replace(site: &mut Site, kind: FileKind, from: &str, to: &str) {
        site.change(kind, |contents| {
            let text = String::from_utf8(contents).unwrap();
            assert!(text.contains(from), "{from:?} is not in the file");
            text.replacen(from, to, 1).into_bytes()
        });
    }

    use FileKind::{Current as CURRENT, History as HISTORY};

    #[test]
    fn the_reference_files_are_accepted() {
        let houses = Site::reference().accept().unwrap();
        assert_eq!(render(Region::Us, &houses.iter().collect::<Vec<_>>(), NOW), reference("Data.lua"));
    }

    #[test]
    fn cut_off_files_are_refused() {
        refused("a cut-off manifest", |site| {
            site.0.get_mut("manifest.json").unwrap().pop();
        });
        for kind in [CURRENT, HISTORY] {
            refused("a cut-off file", |site| {
                let path = site.path(113, kind);
                site.0.get_mut(&path).unwrap().pop();
            });
            refused("a cut-off file with the right name", |site| {
                site.change(kind, |mut contents| {
                    contents.pop();
                    contents
                })
            });
        }
    }

    #[test]
    fn contents_must_match_the_name() {
        for kind in [CURRENT, HISTORY] {
            let mut site = Site::reference();
            let path = site.path(113, kind);
            site.0.get_mut(&path).unwrap().push(b'\n');
            assert_eq!(site.accept().unwrap_err(), Refused::Bad("a file doesn't match its name"));
        }
    }

    #[test]
    fn another_houses_file_is_refused() {
        refused("the other faction's prices", |site| {
            let other = site.0[&site.path(110, CURRENT)].clone();
            site.change(CURRENT, |_| other);
        });
        refused("the other faction's history", |site| {
            let other = site.0[&site.path(110, HISTORY)].clone();
            site.change(HISTORY, |_| other);
        });
        refused("the name of another house's file", |site| {
            let (own, other) = (site.path(113, CURRENT), site.path(110, CURRENT));
            site.change_text("manifest.json", &own, &other);
        });
        refused("the history as the prices", |site| {
            let (own, other) = (site.path(113, CURRENT), site.path(113, HISTORY));
            site.change_text("manifest.json", &own, &other);
        });
        refused("prices from the other region", |site| replace(site, CURRENT, r#""US""#, r#""EU""#));
        refused("history from the other region", |site| replace(site, HISTORY, r#""US""#, r#""EU""#));
    }

    #[test]
    fn a_newer_format_is_recognised_even_if_everything_else_changed() {
        assert_eq!(manifest(br#"{"format":2,"markets":{}}"#).unwrap_err(), Refused::TooNew);
        let mut site = Site::reference();
        replace(&mut site, CURRENT, r#""format":1"#, r#""format":2"#);
        assert_eq!(site.accept().unwrap_err(), Refused::TooNew);
        let mut site = Site::reference();
        replace(&mut site, HISTORY, r#""format":1"#, r#""format":2"#);
        assert_eq!(site.accept().unwrap_err(), Refused::TooNew);
        refused("format 0", |site| site.change_text("manifest.json", r#""format":1"#, r#""format":0"#));
        refused("no format", |site| site.change_text("manifest.json", r#""format":1,"#, ""));
    }

    #[test]
    fn file_names_that_lead_elsewhere_are_refused() {
        let hash = "0123456789abcdef.json";
        for bad in [
            format!("../../us/113/current-{hash}"),
            format!("https://example.com/us/113/current-{hash}"),
            format!("//example.com/us/113/current-{hash}"),
            format!("us/113/current-{hash}?x=1"),
            "us/113/current-/../../../x.json".into(),
        ] {
            let mut site = Site::reference();
            let own = site.path(113, CURRENT);
            site.change_text("manifest.json", &own, &bad);
            // Refused before anything is downloaded, also for houses nobody chose.
            assert!(manifest(&site.0["manifest.json"]).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn a_manifest_lists_each_house_once() {
        refused("a house twice", |site| {
            let text = String::from_utf8(site.0["manifest.json"].clone()).unwrap();
            let last = text.rfind(r#",{"region""#).unwrap();
            let house = text[last..text.len() - 2].to_string();
            site.0.insert("manifest.json".into(), format!("{}{house}]}}", &text[..text.len() - 2]).into_bytes());
        });
        refused("two houses for one faction", |site| {
            site.change_text("manifest.json", r#""faction":"Blackwater""#, r#""faction":"Horde""#)
        });
        refused("an unknown ruleset", |site| site.change_text("manifest.json", r#""PvP""#, r#""PvP\" x=\"""#));
    }

    #[test]
    fn impossible_numbers_are_refused() {
        for (from, to) in [
            ("[98,2540,95,110,340]", "[0,2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[-98,2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[98.5,2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[1e3,2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[\"98\",2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[null,2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[9007199254740993,2540,95,110,340]"),
            ("[98,2540,95,110,340]", "[98,2540,0,110,340]"),
            ("[98,2540,95,110,340]", "[98,2540,111,110,340]"),
            ("[98,2540,95,110,340]", "[98,2540,95,9007199254740993,340]"),
            ("[98,2540,95,110,340]", "[98,2540,95,110,0]"),
            ("[98,2540,95,110,340]", "[98,2540,95,110,9007199254740993]"),
            ("[98,2540,95,110,340]", "[98,2540,95,110]"),
            ("[98,2540,95,110,340]", "[98]"),
        ] {
            refused(to, |site| replace(site, CURRENT, from, to));
        }
        for to in ["[0,104,512]", "[105,104,512]", "[90,104,0]", "[90,9007199254740993,512]", "[90,104]", "[90,-1,2]"] {
            refused(to, |site| replace(site, HISTORY, "[90,104,512]", to));
        }
    }

    #[test]
    fn impossible_days_are_refused() {
        for (from, to) in [
            ("[51000,2535]", "[51000,2541]"),
            ("[51000,2535]", "[51000,4294967296]"),
            ("[51000,2535]", "[51000,2535,1,2,3]"),
            (r#""day":2540"#, r#""day":2539"#),
            (r#""day":2540"#, r#""day":2541"#),
            (r#""snapshot":1797334200"#, r#""snapshot":1797334201"#),
        ] {
            refused(to, |site| replace(site, CURRENT, from, to));
        }
        refused("another day's history", |site| replace(site, HISTORY, r#""day":2539"#, r#""day":2538"#));
        refused("today's prices for a suffix", |site| {
            replace(site, CURRENT, r#""15231:12721":[41000,2540]"#, r#""15231:12721":[41000,2540,1,1,1]"#)
        });
    }

    #[test]
    fn prices_from_the_future_point_to_a_wrong_clock() {
        let site = Site::reference();
        let house = site.manifest().houses.into_iter().find(|h| h.region == Region::Us && h.id == 113).unwrap();
        let read = |now| current(&site.0[&house.current], &house, now).map(|file| file.day);
        assert_eq!(read(NOW), Ok(2540));
        assert_eq!(read(NOW - 86_400), Ok(2540), "half a time zone away or a little late is fine");
        assert_eq!(read(NOW - 2 * 86_400), Err(Refused::Future));
    }

    #[test]
    fn keys_with_anything_but_ids_are_refused() {
        for key in [
            r"1]=os.exit(),[1",
            r#"1\"]=os.exit(),[\"1"#,
            r"1\n",
            r"1:2:3",
            r"01",
            r"0",
            r"item",
            r"",
            r"1 ",
            r"4294967296",
            r"2589\u0000",
        ] {
            refused(key, |site| replace(site, CURRENT, r#""2589":"#, &format!(r#""{key}":"#)));
            refused(key, |site| replace(site, HISTORY, r#""2589":"#, &format!(r#""{key}":"#)));
        }
        refused("history for a suffix", |site| replace(site, HISTORY, r#""2589":"#, r#""2589:1":"#));
    }

    #[test]
    fn a_house_may_only_have_as_many_values_as_a_lua_function_holds() {
        let with_items = |count: u32| {
            let mut site = Site::reference();
            site.change(CURRENT, |_| {
                // Two values each: the key and the price.
                let items: Vec<_> = (1..=count).map(|n| format!(r#""5:{n}":[{n},2540]"#)).collect();
                let head = r#"{"format":1,"region":"US","id":113,"snapshot":1797334200,"day":2540,"items":{"#;
                format!("{head}{}}}}}", items.join(",")).into_bytes()
            });
            site.accept().map(|_| ())
        };
        assert_eq!(with_items(130_000), Ok(()));
        assert_eq!(with_items(132_000), Err(Refused::Bad("a house has too many items")));
    }

    /// Panics unless every line is one that `render` writes for checked data, in the right order.
    pub fn assert_expected_form(text: &str) {
        let ruleset = "(PvP|Normal|Hardcore|RP|RP-PvP)";
        let faction = "(Alliance|Horde|Blackwater)";
        let full = |pattern: &str| Regex::new(&format!("^{pattern}$")).unwrap();
        let credit = full(
            r"-- Prices: Blizzard Entertainment Game Data API\. Written by importer-tray, which replaces this file\.",
        );
        let start = full(r#"IMPORTATOR_DATA = \{ format = 1, region = "(EU|US)", written = \d+, houses = \{"#);
        let house = full(&format!(
            r#"\{{ id = \d+, ruleset = "{ruleset}", faction = "{faction}", snapshot = \d+, items = function\(\) return \{{"#
        ));
        let row = full(r#"(\[\d+\]=\{\d+,\d+(,"\d+,\d+,\d+(;(\d+,\d+,\d+)?)*")?\},|\["\d+:\d+"\]=\{\d+,\d+\},)"#);

        assert!(text.ends_with('\n') && !text.contains('\r'));
        let mut lines = text.strip_suffix('\n').unwrap().split('\n');
        let mut expect = |pattern: &Regex| {
            let line = lines.next().unwrap_or_default();
            assert!(pattern.is_match(line), "unexpected line: {line:?}");
        };
        expect(&credit);
        expect(&start);
        let mut inside = false;
        let rest: Vec<_> = lines.collect();
        let (last, body) = rest.split_last().unwrap();
        for line in body {
            let fits = match inside {
                false => house.is_match(line),
                true if *line == "} end }," => true,
                true => row.is_match(line),
            };
            assert!(fits, "unexpected line: {line:?}");
            inside = !inside || *line != "} end },";
        }
        assert!(!inside && *last == "} }", "unexpected end: {last:?}");
    }

    /// Always gives the same numbers, so a failure can be repeated.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit.max(1) as u64) as usize
        }
        fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
            &from[self.below(from.len())]
        }
    }

    fn damage(random: &mut Random, mut bytes: Vec<u8>) -> Vec<u8> {
        const SNIPPETS: [&str; 24] = [
            "\"",
            "\\",
            "\n",
            "\\n",
            "\\\"",
            "]]",
            "--",
            "}",
            "{",
            "[",
            "]",
            ",",
            ":",
            "0",
            "-1",
            "1e9",
            "null",
            ";",
            "99999999999999999999",
            "]=os.exit(),[",
            "\"] = os.exit(), [\"",
            "\\u0022",
            "\u{e4}",
            "\\u0000",
        ];
        for _ in 0..1 + random.below(3) {
            let at = random.below(bytes.len());
            let end = (at + 1 + random.below(12)).min(bytes.len());
            match random.below(16) {
                0 => bytes[at] = random.below(256) as u8,
                1 => bytes[at] = *random.pick(b"0123456789"),
                2 => drop(bytes.drain(at..end)),
                3 => bytes.truncate(at.max(1)),
                4 => {
                    let part = bytes[at..end].to_vec();
                    let to = random.below(bytes.len());
                    bytes.splice(to..to, part);
                }
                5 => drop(bytes.splice(at..at, random.pick(&SNIPPETS).bytes())),
                // Another digit for an existing one usually stays valid.
                _ => {
                    if let Some(digit) = (at..bytes.len()).find(|n| bytes[*n].is_ascii_digit()) {
                        bytes[digit] = *random.pick(b"123456789");
                    }
                }
            }
            if bytes.is_empty() {
                break;
            }
        }
        bytes
    }

    #[test]
    fn damaged_files_are_refused_or_still_give_the_expected_form() {
        let mut random = Random(0x1A2B_3C4D_5E6F);
        let (mut accepted, mut changed, mut refused) = (0, 0, 0);
        for _ in 0..10_000 {
            let mut site = Site::reference();
            match random.below(5) {
                0 => {
                    let manifest = damage(&mut random, site.0["manifest.json"].clone());
                    site.0.insert("manifest.json".into(), manifest);
                }
                1 | 2 => site.change(CURRENT, |contents| damage(&mut random, contents)),
                _ => site.change(HISTORY, |contents| damage(&mut random, contents)),
            }
            match site.accept() {
                Err(_) => refused += 1,
                Ok(houses) => {
                    let text = render(Region::Us, &houses.iter().collect::<Vec<_>>(), NOW);
                    assert_expected_form(&text);
                    accepted += 1;
                    changed += usize::from(text != reference("Data.lua"));
                }
            }
        }
        // Both ways have to be taken often, or this would prove little.
        assert!(refused > 2000 && changed > 1000, "{refused} refused, {accepted} accepted, {changed} changed");
    }

    #[test]
    fn the_form_check_notices_anything_unexpected() {
        let good = reference("Data.lua");
        assert_expected_form(&good);
        for (from, to) in [
            ("[7]=", "[os.exit()]="),
            ("} end },\n", "} end },\nos.exit()\n"),
            ("} }\n", "} } os.exit()\n"),
            ("} }\n", ""),
            ("\"Horde\"", "\"Horde\" .. x"),
            (",2520}", ",2520,\"1\"}"),
            ("[2589]={120", "[2589]={-120"),
            ("-- Prices", "Prices"),
        ] {
            assert!(good.contains(from));
            let bad = good.replacen(from, to, 1);
            assert!(std::panic::catch_unwind(|| assert_expected_form(&bad)).is_err(), "missed {to:?}");
        }
    }
}
