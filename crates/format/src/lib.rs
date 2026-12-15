// SPDX-License-Identifier: GPL-3.0-or-later
//! The files importer-server publishes and importer-tray reads.

use serde::de::{Error, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// The version of the published files.
pub const FORMAT: u32 = 1;

/// Blizzard's API terms ask for the source to be credited.
pub const SOURCE: &str = "Blizzard Entertainment Game Data API";

const DAY_ZERO: u64 = 1_577_836_800; // 1 January 2020, 00:00 UTC

/// The whole UTC days since 1 January 2020 at a Unix time.
pub fn day(unix: u64) -> u32 {
    (unix.saturating_sub(DAY_ZERO) / 86_400) as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Region {
    Eu,
    Us,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Ruleset {
    PvP,
    Normal,
    Hardcore,
    #[serde(rename = "RP")]
    Rp,
    #[serde(rename = "RP-PvP")]
    RpPvP,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Faction {
    Alliance,
    Horde,
    Blackwater,
}

/// The same names the files use.
macro_rules! display_as {
    ($type:ident { $($variant:ident => $name:literal),+ }) => {
        impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(match self { $($type::$variant => $name),+ })
            }
        }
    };
}
display_as!(Region { Eu => "EU", Us => "US" });
display_as!(Ruleset { PvP => "PvP", Normal => "Normal", Hardcore => "Hardcore", Rp => "RP", RpPvP => "RP-PvP" });
display_as!(Faction { Alliance => "Alliance", Horde => "Horde", Blackwater => "Blackwater" });

/// One auction house. Both regions use the same IDs.
#[derive(Clone, Copy, Debug)]
pub struct House {
    pub id: u32,
    pub ruleset: Ruleset,
    pub faction: Faction,
}

const fn house(id: u32, ruleset: Ruleset, faction: Faction) -> House {
    House { id, ruleset, faction }
}

/// Blizzard's API does not say which ruleset a house belongs to. US 113 was matched to in-game scans.
/// The RP and RP-PvP rows come from a forum post and still need checking in game.
pub const HOUSES: [House; 15] = [
    house(110, Ruleset::PvP, Faction::Alliance),
    house(111, Ruleset::Normal, Faction::Alliance),
    house(112, Ruleset::Hardcore, Faction::Alliance),
    house(113, Ruleset::PvP, Faction::Horde),
    house(114, Ruleset::Normal, Faction::Horde),
    house(115, Ruleset::Hardcore, Faction::Horde),
    house(116, Ruleset::PvP, Faction::Blackwater),
    house(117, Ruleset::Normal, Faction::Blackwater),
    house(118, Ruleset::Hardcore, Faction::Blackwater),
    house(119, Ruleset::Rp, Faction::Alliance),
    house(120, Ruleset::Rp, Faction::Horde),
    house(121, Ruleset::Rp, Faction::Blackwater),
    house(123, Ruleset::RpPvP, Faction::Alliance),
    house(124, Ruleset::RpPvP, Faction::Horde),
    house(125, Ruleset::RpPvP, Faction::Blackwater),
];

/// The two files of a house.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Current,
    History,
}

const HASH_LENGTH: usize = 16;

impl FileKind {
    fn prefix(self, region: Region, house: u32) -> String {
        let region = region.to_string().to_lowercase();
        let kind = match self {
            FileKind::Current => "current",
            FileKind::History => "history",
        };
        format!("{region}/{house}/{kind}-")
    }

    /// Where a file with these contents is published. The name depends on the contents, so a
    /// published file never changes.
    pub fn path(self, region: Region, house: u32, contents: &[u8]) -> String {
        let digest = Sha256::digest(contents);
        let hash: String = digest.iter().take(HASH_LENGTH / 2).map(|byte| format!("{byte:02x}")).collect();
        format!("{}{hash}.json", self.prefix(region, house))
    }

    /// Whether `path` is one that this kind of file of this house could have.
    pub fn is_path(self, region: Region, house: u32, path: &str) -> bool {
        path.strip_prefix(&self.prefix(region, house)).and_then(|rest| rest.strip_suffix(".json")).is_some_and(|hash| {
            hash.len() == HASH_LENGTH && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
    }
}

/// What a price belongs to: an item, or one suffix of an item ("of the Monkey").
/// Written as `item` or `item:bonus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub item: u32,
    pub bonus: Option<u32>,
}

impl Key {
    pub const fn plain(item: u32) -> Self {
        Key { item, bonus: None }
    }

    pub const fn suffixed(item: u32, bonus: u32) -> Self {
        Key { item, bonus: Some(bonus) }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.bonus {
            None => write!(f, "{}", self.item),
            Some(bonus) => write!(f, "{}:{}", self.item, bonus),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadKey;

impl fmt::Display for BadKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("expected an item ID, or an item ID and a bonus ID")
    }
}

impl FromStr for Key {
    type Err = BadKey;

    /// Strict, because the tray app writes these into a Lua file.
    fn from_str(text: &str) -> Result<Self, BadKey> {
        fn id(text: &str) -> Result<u32, BadKey> {
            if text.starts_with('0') || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(BadKey);
            }
            text.parse().map_err(|_| BadKey)
        }
        match text.split_once(':') {
            None => Ok(Key::plain(id(text)?)),
            Some((item, bonus)) => Ok(Key::suffixed(id(item)?, id(bonus)?)),
        }
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = Key;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "{BadKey}")
            }
            fn visit_str<E: Error>(self, text: &str) -> Result<Key, E> {
                text.parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_str(KeyVisitor)
    }
}

/// One day of one item, written as `[low, high, quantity]`. Low and high are the lowest and highest
/// of the day's lowest prices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(u64, u64, u64)", into = "(u64, u64, u64)")]
pub struct Daily {
    pub low: u64,
    pub high: u64,
    pub quantity: u64,
}

impl From<(u64, u64, u64)> for Daily {
    fn from((low, high, quantity): (u64, u64, u64)) -> Self {
        Daily { low, high, quantity }
    }
}

impl From<Daily> for (u64, u64, u64) {
    fn from(daily: Daily) -> Self {
        (daily.low, daily.high, daily.quantity)
    }
}

/// The current price of one key, written as `[price, day]` or `[price, day, low, high, quantity]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    /// The lowest unit price in the latest list that contained it, in copper.
    pub price: u64,
    /// The day it was last seen.
    pub day: u32,
    /// Only for plain items seen on the file's own day. Earlier days are in the history file.
    pub today: Option<Daily>,
}

impl Serialize for Price {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(if self.today.is_some() { 5 } else { 2 }))?;
        seq.serialize_element(&self.price)?;
        seq.serialize_element(&self.day)?;
        if let Some(today) = self.today {
            seq.serialize_element(&today.low)?;
            seq.serialize_element(&today.high)?;
            seq.serialize_element(&today.quantity)?;
        }
        seq.end()
    }
}

impl<'de> Deserialize<'de> for Price {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PriceVisitor;
        impl<'de> Visitor<'de> for PriceVisitor {
            type Value = Price;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("[price, day] or [price, day, low, high, quantity]")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Price, A::Error> {
                let price = seq.next_element()?.ok_or_else(|| A::Error::invalid_length(0, &self))?;
                let day = seq.next_element()?.ok_or_else(|| A::Error::invalid_length(1, &self))?;
                let today = match seq.next_element()? {
                    None => None,
                    Some(low) => Some(Daily {
                        low,
                        high: seq.next_element()?.ok_or_else(|| A::Error::invalid_length(3, &self))?,
                        quantity: seq.next_element()?.ok_or_else(|| A::Error::invalid_length(4, &self))?,
                    }),
                };
                Ok(Price { price, day, today })
            }
        }
        deserializer.deserialize_seq(PriceVisitor)
    }
}

/// `manifest.json`: every house that has prices, and where its files are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub source: String,
    pub houses: Vec<ManifestHouse>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManifestHouse {
    pub region: Region,
    pub id: u32,
    pub ruleset: Ruleset,
    pub faction: Faction,
    /// When Blizzard made the newer of the house's two lists, as a Unix time.
    pub snapshot: u64,
    /// Relative to the folder the manifest is in.
    pub current: String,
    pub history: String,
}

/// `current-<hash>.json`: the latest price of everything seen recently in one house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Current {
    pub format: u32,
    pub region: Region,
    pub id: u32,
    pub snapshot: u64,
    pub day: u32,
    pub items: BTreeMap<Key, Price>,
}

/// `history-<hash>.json`: the days before the current file's day, for plain items.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub format: u32,
    pub region: Region,
    pub id: u32,
    /// The day of the first entry in each list. Each next entry is one day earlier.
    pub day: u32,
    /// `None` is a day the item was not seen.
    pub items: BTreeMap<u32, Vec<Option<Daily>>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn days_are_whole_utc_days_since_2020() {
        assert_eq!(day(1_577_836_800), 0);
        assert_eq!(day(1_577_836_799 + 86_400), 0);
        assert_eq!(day(1_797_344_986), 2540); // 15 December 2026
    }

    #[test]
    fn every_house_is_listed_once() {
        assert_eq!(HOUSES.len(), 15);
        assert_eq!(HOUSES.iter().map(|h| h.id).collect::<HashSet<_>>().len(), 15);
        assert_eq!(HOUSES.iter().map(|h| (h.ruleset, h.faction)).collect::<HashSet<_>>().len(), 15);
        let names = |id| {
            let house = HOUSES.iter().find(|h| h.id == id).unwrap();
            serde_json::to_string(&(house.ruleset, house.faction)).unwrap()
        };
        assert_eq!(names(113), r#"["PvP","Horde"]"#);
        assert_eq!(names(111), r#"["Normal","Alliance"]"#);
        assert_eq!(names(118), r#"["Hardcore","Blackwater"]"#);
        assert_eq!(names(120), r#"["RP","Horde"]"#);
        assert_eq!(names(125), r#"["RP-PvP","Blackwater"]"#);
    }

    #[test]
    fn names_are_the_same_in_logs_and_files() {
        for house in HOUSES {
            assert_eq!(serde_json::to_string(&house.ruleset).unwrap(), format!("\"{}\"", house.ruleset));
            assert_eq!(serde_json::to_string(&house.faction).unwrap(), format!("\"{}\"", house.faction));
        }
        for region in [Region::Eu, Region::Us] {
            assert_eq!(serde_json::to_string(&region).unwrap(), format!("\"{region}\""));
        }
    }

    #[test]
    fn keys_accept_only_an_item_or_an_item_and_a_bonus() {
        assert_eq!("2589".parse(), Ok(Key::plain(2589)));
        assert_eq!("15231:12721".parse(), Ok(Key::suffixed(15231, 12721)));
        assert_eq!(Key::plain(2589).to_string(), "2589");
        assert_eq!(Key::suffixed(15231, 12721).to_string(), "15231:12721");
        for bad in [
            "",
            "0",
            "01",
            "+1",
            "-1",
            " 1",
            "1 ",
            "1:",
            ":1",
            "1:0",
            "1:02",
            "1:2:3",
            "1.5",
            "0x1",
            "4294967296",
            "1]=os",
        ] {
            assert!(bad.parse::<Key>().is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn file_names_depend_on_the_house_and_the_contents() {
        let path = FileKind::Current.path(Region::Us, 113, b"{}");
        assert_eq!(path, "us/113/current-44136fa355b3678a.json");
        assert_eq!(FileKind::History.path(Region::Eu, 110, b"{}"), "eu/110/history-44136fa355b3678a.json");
        assert!(FileKind::Current.is_path(Region::Us, 113, &path));
        assert!(!FileKind::History.is_path(Region::Us, 113, &path));
        assert!(!FileKind::Current.is_path(Region::Eu, 113, &path));
        assert!(!FileKind::Current.is_path(Region::Us, 11, &path));
    }

    #[test]
    fn file_names_that_lead_elsewhere_are_refused() {
        for bad in [
            "",
            "us/113/current-.json",
            "us/113/current-44136fa355b3678.json",
            "us/113/current-44136fa355b3678a0.json",
            "us/113/current-44136FA355B3678A.json",
            "us/113/current-44136fa355b3678a.json?x",
            "us/113/current-44136fa355b3678a",
            "us/113/current-../../../../etc/pw.json",
            "/us/113/current-44136fa355b3678a.json",
            "./us/113/current-44136fa355b3678a.json",
            "../us/113/current-44136fa355b3678a.json",
            "https://example.com/us/113/current-44136fa355b3678a.json",
            "us/113/current-44136fa355b3678\u{e4}.json",
        ] {
            assert!(!FileKind::Current.is_path(Region::Us, 113, bad), "accepted {bad:?}");
        }
    }

    fn round_trip<T: Serialize + for<'a> Deserialize<'a> + PartialEq + std::fmt::Debug>(value: T, json: &str) {
        assert_eq!(serde_json::to_string(&value).unwrap(), json);
        assert_eq!(serde_json::from_str::<T>(json).unwrap(), value);
    }

    #[test]
    fn manifest_matches_the_spec() {
        round_trip(
            Manifest {
                format: FORMAT,
                source: SOURCE.into(),
                houses: vec![ManifestHouse {
                    region: Region::Us,
                    id: 113,
                    ruleset: Ruleset::PvP,
                    faction: Faction::Horde,
                    snapshot: 1_797_344_986,
                    current: "us/113/current-aa.json".into(),
                    history: "us/113/history-bb.json".into(),
                }],
            },
            concat!(
                r#"{"format":1,"source":"Blizzard Entertainment Game Data API","houses":["#,
                r#"{"region":"US","id":113,"ruleset":"PvP","faction":"Horde","snapshot":1797344986,"#,
                r#""current":"us/113/current-aa.json","history":"us/113/history-bb.json"}]}"#
            ),
        );
    }

    #[test]
    fn current_matches_the_spec() {
        round_trip(
            Current {
                format: FORMAT,
                region: Region::Us,
                id: 113,
                snapshot: 1_797_344_986,
                day: 2540,
                items: BTreeMap::from([
                    (
                        Key::plain(2589),
                        Price { price: 98, day: 2540, today: Some(Daily { low: 95, high: 110, quantity: 340 }) },
                    ),
                    (Key::suffixed(15231, 12721), Price { price: 41000, day: 2540, today: None }),
                    (Key::plain(19726), Price { price: 51000, day: 2535, today: None }),
                ]),
            },
            concat!(
                r#"{"format":1,"region":"US","id":113,"snapshot":1797344986,"day":2540,"items":{"#,
                r#""2589":[98,2540,95,110,340],"15231:12721":[41000,2540],"19726":[51000,2535]}}"#
            ),
        );
    }

    #[test]
    fn history_matches_the_spec() {
        round_trip(
            History {
                format: FORMAT,
                region: Region::Us,
                id: 113,
                day: 2539,
                items: BTreeMap::from([(
                    2589,
                    vec![
                        Some(Daily { low: 90, high: 104, quantity: 512 }),
                        None,
                        Some(Daily { low: 88, high: 101, quantity: 420 }),
                    ],
                )]),
            },
            r#"{"format":1,"region":"US","id":113,"day":2539,"items":{"2589":[[90,104,512],null,[88,101,420]]}}"#,
        );
    }

    #[test]
    fn malformed_entries_are_refused() {
        for bad in ["[98]", "[98,2540,95]", "[98,2540,95,110,340,1]", "[-1,2540]", r#"["98",2540]"#, "98"] {
            assert!(serde_json::from_str::<Price>(bad).is_err(), "accepted {bad}");
        }
        for bad in ["[1,2]", "[1,2,3,4]", "[1,-2,3]"] {
            assert!(serde_json::from_str::<Daily>(bad).is_err(), "accepted {bad}");
        }
    }
}
