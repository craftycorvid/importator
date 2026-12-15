// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns one auction or commodity list into the lowest price and total quantity of each item.

use crate::suffixes::Suffixes;
use importator_format::Key;
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::io::{BufReader, Read};

/// The game counts in floating point, which is exact up to here. Larger numbers are not real prices.
const MAX_NUMBER: u64 = 1 << 53;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The lowest unit price, in copper.
    pub price: u64,
    /// The number of items listed at any price.
    pub quantity: u64,
}

impl Offer {
    fn merge(&mut self, other: Offer) {
        self.price = self.price.min(other.price);
        self.quantity = self.quantity.saturating_add(other.quantity).min(MAX_NUMBER);
    }
}

#[derive(Debug, Default)]
pub struct Reduced {
    pub offers: HashMap<Key, Offer>,
    /// Bonus IDs that are not in the suffix table.
    pub unknown: BTreeSet<u32>,
}

/// Reads a list as a stream, so a 20 MB one is never in memory whole.
pub fn reduce(list: impl Read, suffixes: &Suffixes) -> Result<Reduced, serde_json::Error> {
    let list: List = serde_json::from_reader(BufReader::with_capacity(64 * 1024, list))?;
    let mut reduced = Reduced::default();
    for ((item, bonuses), offer) in list.auctions.0 {
        let mut add = |key| {
            reduced.offers.entry(key).and_modify(|o| o.merge(offer)).or_insert(offer);
        };
        add(Key::plain(item));
        // Anything but exactly one known suffix could be a different item, so it gets no price of its own.
        if let [bonus] = bonuses[..]
            && let Some(published) = suffixes.published(bonus)
        {
            add(Key::suffixed(item, published));
        }
        reduced.unknown.extend(bonuses.iter().filter(|bonus| suffixes.published(**bonus).is_none()));
    }
    Ok(reduced)
}

#[derive(Deserialize)]
struct List {
    /// Missing when the house is empty.
    #[serde(default)]
    auctions: Offers,
}

#[derive(Deserialize)]
struct Auction {
    item: Item,
    quantity: u64,
    /// For the whole auction. Missing when it only takes bids.
    buyout: Option<u64>,
    /// Commodities have this instead of a buyout.
    unit_price: Option<u64>,
}

#[derive(Deserialize)]
struct Item {
    id: u32,
    #[serde(default)]
    bonus_lists: Vec<u32>,
}

/// The offers for each item and its exact bonus IDs.
#[derive(Default)]
struct Offers(HashMap<(u32, Vec<u32>), Offer>);

impl<'de> Deserialize<'de> for Offers {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OffersVisitor;
        impl<'de> Visitor<'de> for OffersVisitor {
            type Value = Offers;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of auctions")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Offers, A::Error> {
                let mut offers = HashMap::new();
                while let Some(Auction { item, quantity, buyout, unit_price }) = seq.next_element()? {
                    if [quantity, buyout.unwrap_or(0), unit_price.unwrap_or(0)].iter().any(|n| *n > MAX_NUMBER) {
                        return Err(A::Error::custom("a price or quantity is impossibly large"));
                    }
                    if item.id == 0 || quantity == 0 {
                        continue;
                    }
                    let price = unit_price.or(buyout.map(|total| total.div_ceil(quantity))).unwrap_or(0);
                    if price > 0 {
                        let offer = Offer { price, quantity };
                        offers
                            .entry((item.id, item.bonus_lists))
                            .and_modify(|o: &mut Offer| o.merge(offer))
                            .or_insert(offer);
                    }
                }
                Ok(Offers(offers))
            }
        }
        deserializer.deserialize_seq(OffersVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reduced(json: &str) -> Reduced {
        reduce(json.as_bytes(), &Suffixes::load()).unwrap()
    }

    fn sorted(reduced: &Reduced) -> Vec<(String, u64, u64)> {
        let mut rows: Vec<_> = reduced.offers.iter().map(|(key, offer)| (*key, offer.price, offer.quantity)).collect();
        rows.sort();
        rows.into_iter().map(|(key, price, quantity)| (key.to_string(), price, quantity)).collect()
    }

    fn rows(json: &str) -> Vec<(String, u64, u64)> {
        sorted(&reduced(json))
    }

    fn row(key: &str, price: u64, quantity: u64) -> (String, u64, u64) {
        (key.into(), price, quantity)
    }

    #[test]
    fn commodities_give_the_lowest_unit_price_and_total_quantity() {
        let json = r#"{"_links":{"self":{"href":"x"}},"auctions":[
            {"id":1,"item":{"id":2589},"quantity":200,"unit_price":110,"time_left":"LONG"},
            {"id":2,"item":{"id":2589},"quantity":5,"unit_price":95,"time_left":"SHORT"},
            {"id":3,"item":{"id":4306},"quantity":1,"unit_price":99999999999,"time_left":"SHORT"}]}"#;
        assert_eq!(rows(json), [row("2589", 95, 205), row("4306", 99_999_999_999, 1)]);
    }

    #[test]
    fn auctions_are_priced_per_unit_and_rounded_up() {
        let json = r#"{"id":113,"name":"Horde Auction House","commodities":{"href":"x"},"auctions":[
            {"id":1,"item":{"id":10},"buyout":100,"quantity":3,"time_left":"LONG"},
            {"id":2,"item":{"id":11},"buyout":100,"bid":50,"quantity":1,"time_left":"LONG"}]}"#;
        assert_eq!(rows(json), [row("10", 34, 3), row("11", 100, 1)]);
    }

    #[test]
    fn auctions_without_a_price_are_ignored() {
        let json = r#"{"auctions":[
            {"id":1,"item":{"id":10},"bid":5,"quantity":1,"time_left":"LONG"},
            {"id":2,"item":{"id":11},"buyout":0,"quantity":1,"time_left":"LONG"},
            {"id":3,"item":{"id":12},"unit_price":7,"quantity":0,"time_left":"LONG"},
            {"id":4,"item":{"id":0},"unit_price":7,"quantity":1,"time_left":"LONG"}]}"#;
        assert_eq!(rows(json), []);
    }

    #[test]
    fn suffixes_with_one_name_share_a_price_and_count_towards_the_plain_item() {
        // 12721 and 13014 are both "of the Monkey"; 12729 is "of Intellect", published as 12688.
        let json = r#"{"auctions":[
            {"id":1,"item":{"id":15231,"context":1,"bonus_lists":[13014],"modifiers":[{"type":28,"value":9}]},"buyout":900,"quantity":1},
            {"id":2,"item":{"id":15231,"bonus_lists":[12721]},"buyout":1000,"quantity":1},
            {"id":3,"item":{"id":15231,"bonus_lists":[12729]},"buyout":400,"quantity":1}]}"#;
        assert_eq!(rows(json), [row("15231", 400, 3), row("15231:12688", 400, 1), row("15231:12721", 900, 2)]);
    }

    #[test]
    fn unknown_bonus_ids_are_reported_and_count_only_towards_the_plain_item() {
        let json = r#"{"auctions":[
            {"id":1,"item":{"id":15231,"bonus_lists":[77]},"buyout":300,"quantity":1},
            {"id":2,"item":{"id":15231,"bonus_lists":[12721,78]},"buyout":500,"quantity":1},
            {"id":3,"item":{"id":15231,"bonus_lists":[]},"buyout":600,"quantity":1}]}"#;
        assert_eq!(rows(json), [row("15231", 300, 3)]);
        assert_eq!(Vec::from_iter(reduced(json).unknown), [77, 78]);
    }

    #[test]
    fn total_quantities_stay_within_what_the_game_can_count() {
        let json = r#"{"auctions":[
            {"id":1,"item":{"id":10},"unit_price":5,"quantity":9007199254740992},
            {"id":2,"item":{"id":10},"unit_price":5,"quantity":9007199254740992}]}"#;
        assert_eq!(rows(json), [row("10", 5, 9_007_199_254_740_992)]);
    }

    #[test]
    fn an_empty_house_has_no_auctions_field() {
        assert_eq!(rows(r#"{"id":112,"name":"Alliance Auction House"}"#), []);
    }

    #[test]
    fn broken_lists_are_refused() {
        let good = r#"{"auctions":[{"id":1,"item":{"id":10},"unit_price":5,"quantity":1}]}"#;
        assert_eq!(rows(good).len(), 1);
        for length in 0..good.len() {
            assert!(reduce(&good.as_bytes()[..length], &Suffixes::load()).is_err(), "accepted {length} bytes");
        }
        for bad in [
            "<html></html>",
            r#"{"auctions":[]} {"#,
            r#"{"auctions":[{"id":1,"item":{"id":10},"unit_price":-5,"quantity":1}]}"#,
            r#"{"auctions":[{"id":1,"item":{},"unit_price":5,"quantity":1}]}"#,
            r#"{"auctions":[{"id":1,"item":{"id":10},"unit_price":9007199254740993,"quantity":1}]}"#,
            r#"{"auctions":[{"id":1,"item":{"id":10},"buyout":18446744073709551615,"quantity":1}]}"#,
            r#"{"auctions":[{"id":1,"item":{"id":10},"unit_price":5,"quantity":18446744073709551615}]}"#,
        ] {
            assert!(reduce(bad.as_bytes(), &Suffixes::load()).is_err(), "accepted {bad}");
        }
    }
}
