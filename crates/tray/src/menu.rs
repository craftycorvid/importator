// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu's entries and what a click on them does to the settings.

use crate::settings::Settings;
use importator_format::{Region, Ruleset};

pub const REGIONS: [Region; 2] = [Region::Eu, Region::Us];
pub const RULESETS: [Ruleset; 5] = [Ruleset::PvP, Ruleset::Normal, Ruleset::Rp, Ruleset::RpPvP, Ruleset::Hardcore];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    UpdateNow,
    Folder,
    Region(Region),
    Ruleset(Ruleset),
    Autostart,
    Quit,
}

impl Item {
    /// The name the menu library knows it by.
    pub fn id(self) -> String {
        match self {
            Item::UpdateNow => "update".into(),
            Item::Folder => "folder".into(),
            Item::Region(region) => format!("region {region}"),
            Item::Ruleset(ruleset) => format!("ruleset {ruleset}"),
            Item::Autostart => "autostart".into(),
            Item::Quit => "quit".into(),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let single = [Item::UpdateNow, Item::Folder, Item::Autostart, Item::Quit].into_iter();
        let mut items = single.chain(REGIONS.map(Item::Region)).chain(RULESETS.map(Item::Ruleset));
        items.find(|item| item.id() == id)
    }
}

impl Settings {
    /// Follows a click on a region or ruleset. Returns whether anything changed.
    pub fn click(&mut self, item: Item) -> bool {
        match item {
            Item::Region(region) => self.region.replace(region) != Some(region),
            Item::Ruleset(clicked) => {
                let old = std::mem::take(&mut self.rulesets);
                self.rulesets.extend(RULESETS.iter().filter(|r| old.contains(r) != (**r == clicked)));
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use importator_format::HOUSES;

    #[test]
    fn every_item_is_found_by_its_id() {
        let mut items = vec![Item::UpdateNow, Item::Folder, Item::Autostart, Item::Quit];
        items.extend(REGIONS.map(Item::Region));
        items.extend(RULESETS.map(Item::Ruleset));
        for item in &items {
            assert_eq!(Item::from_id(&item.id()), Some(*item));
        }
        assert_eq!(Item::from_id("something else"), None);
    }

    #[test]
    fn every_ruleset_can_be_chosen() {
        assert!(HOUSES.iter().all(|house| RULESETS.contains(&house.ruleset)));
    }

    #[test]
    fn one_region_is_chosen_at_a_time() {
        let mut settings = Settings::default();
        assert!(settings.click(Item::Region(Region::Us)));
        assert_eq!(settings.region, Some(Region::Us));
        assert!(!settings.click(Item::Region(Region::Us)), "a second click doesn't take it away");
        assert_eq!(settings.region, Some(Region::Us));
        assert!(settings.click(Item::Region(Region::Eu)));
        assert_eq!(settings.region, Some(Region::Eu));
    }

    #[test]
    fn rulesets_are_ticked_and_unticked() {
        let mut settings = Settings::default();
        assert!(settings.click(Item::Ruleset(Ruleset::RpPvP)));
        assert!(settings.click(Item::Ruleset(Ruleset::PvP)));
        assert_eq!(settings.rulesets, [Ruleset::PvP, Ruleset::RpPvP], "in the menu's order");
        assert!(settings.click(Item::Ruleset(Ruleset::PvP)));
        assert_eq!(settings.rulesets, [Ruleset::RpPvP]);
    }

    #[test]
    fn other_items_change_no_settings() {
        let mut settings = Settings::default();
        for item in [Item::UpdateNow, Item::Folder, Item::Autostart, Item::Quit] {
            assert!(!settings.click(item));
        }
        assert_eq!(settings, Settings::default());
    }
}
