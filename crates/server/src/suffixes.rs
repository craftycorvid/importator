// SPDX-License-Identifier: GPL-3.0-or-later
//! Which bonus IDs are suffixes ("of the Monkey"), and the ID each is published under.

use std::collections::HashMap;

/// Built by `tools/update_suffixes.py`.
const TABLE: &str = include_str!("../suffixes.csv");

/// Bonus ID, published ID and name.
fn rows() -> impl Iterator<Item = (u32, u32, &'static str)> {
    TABLE.lines().filter(|line| !line.starts_with('#')).map(|line| {
        let mut fields = line.splitn(3, ',');
        let mut next = || fields.next().expect("suffixes.csv has three fields per row");
        let mut id = || next().parse().expect("suffixes.csv starts each row with two numbers");
        (id(), id(), next())
    })
}

pub struct Suffixes(HashMap<u32, u32>);

impl Suffixes {
    pub fn load() -> Self {
        Suffixes(rows().map(|(bonus, published, _)| (bonus, published)).collect())
    }

    /// The ID a suffix is published under, or `None` for a bonus that is not a known suffix.
    pub fn published(&self, bonus: u32) -> Option<u32> {
        self.0.get(&bonus).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn every_suffix_is_published_under_the_lowest_id_with_its_name() {
        let rows: Vec<_> = rows().collect();
        assert_eq!(rows.len(), 344);
        let mut lowest = HashMap::new();
        for (bonus, _, name) in &rows {
            let id = lowest.entry(*name).or_insert(*bonus);
            *id = (*id).min(*bonus);
        }
        assert_eq!(lowest.len(), 49);
        for (bonus, published, name) in rows {
            assert!(name.starts_with("of "), "{name}");
            assert_eq!(published, lowest[name], "{bonus} {name}");
        }
    }

    #[test]
    fn looks_up_known_and_unknown_ids() {
        let suffixes = Suffixes::load();
        assert_eq!(suffixes.published(12721), Some(12721)); // of the Monkey
        assert_eq!(suffixes.published(13014), Some(12721)); // also of the Monkey
        assert_eq!(suffixes.published(13758), None); // a test entry in the game's data
        assert_eq!(suffixes.published(1), None);
    }
}
