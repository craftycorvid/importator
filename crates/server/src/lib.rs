// SPDX-License-Identifier: GPL-3.0-or-later
//! Collects WoW: Forever auction prices and publishes them as small files.

pub mod publish;
pub mod reduce;
pub mod store;
pub mod suffixes;

use importator_format::{HOUSES, House, Region};
use std::fmt;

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
