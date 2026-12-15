// SPDX-License-Identifier: GPL-3.0-or-later
//! The SQLite database: current prices, 30 days of daily prices, and what has been published.

use crate::reduce::Reduced;
use crate::{Kind, Market, Result, markets};
use importator_format::{Daily, Key, Region, day};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

/// Blizzard's API terms allow keeping its data for 30 days: today and the 29 days before it.
pub const KEEP_DAYS: u32 = 30;

const VERSION: i64 = 1;

// `market` is Market::id(). `daily` has the day before the item, so a snapshot only touches today's
// part of the table and an expired day is one block. `house` holds the manifest as it was last
// published. `file` has every file ever written and not yet deleted, the day it was built, and when it
// was replaced.
const SCHEMA: &str = "
    CREATE TABLE list (market INTEGER, kind INTEGER, modified INTEGER NOT NULL, PRIMARY KEY (market, kind)) WITHOUT ROWID;
    CREATE TABLE price (market INTEGER, item INTEGER, bonus INTEGER, price INTEGER NOT NULL, day INTEGER NOT NULL,
        PRIMARY KEY (market, item, bonus)) WITHOUT ROWID;
    CREATE TABLE daily (market INTEGER, day INTEGER, item INTEGER, low INTEGER NOT NULL, high INTEGER NOT NULL,
        quantity INTEGER NOT NULL, PRIMARY KEY (market, day, item)) WITHOUT ROWID;
    CREATE TABLE house (market INTEGER PRIMARY KEY, marked INTEGER NOT NULL, built INTEGER,
        snapshot INTEGER, current TEXT, history TEXT);
    CREATE TABLE file (path TEXT PRIMARY KEY, built INTEGER NOT NULL, replaced INTEGER) WITHOUT ROWID;
";

impl Market {
    /// The number the database uses: the game's region number, then the house.
    fn id(self) -> i64 {
        let region = match self.region {
            Region::Us => 1,
            Region::Eu => 3,
        };
        region * 1000 + i64::from(self.house.id)
    }
}

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Store::new(Connection::open(path)?)
    }

    fn new(mut db: Connection) -> Result<Self> {
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > VERSION {
            return Err("the database was made by a newer version of importer-server".into());
        }
        if version == 0 {
            let change = db.transaction()?;
            change.execute_batch(SCHEMA)?;
            change.pragma_update(None, "user_version", VERSION)?;
            change.commit()?;
        }
        Ok(Store { db })
    }

    /// The `Last-Modified` time of the last list that was saved.
    pub fn modified(&self, market: Market, kind: Kind) -> Result<Option<u64>> {
        let sql = "SELECT modified FROM list WHERE market = ? AND kind = ?";
        Ok(self.db.query_row(sql, params![market.id(), kind as i64], |row| row.get(0)).optional()?)
    }

    /// Saves one list completely or not at all, and marks the house as needing new files.
    /// Returns false, changing nothing, unless the list is newer than the last one.
    pub fn save(&mut self, market: Market, kind: Kind, modified: u64, list: &Reduced) -> Result<bool> {
        if self.modified(market, kind)?.is_some_and(|last| modified <= last) {
            return Ok(false);
        }
        let mut offers: Vec<_> = list.offers.iter().collect();
        offers.sort_by_key(|(key, _)| **key); // in the tables' own order, which is much faster
        let (id, day) = (market.id(), day(modified));

        let change = self.db.transaction()?;
        {
            let mut price = change.prepare(
                "INSERT INTO price VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT DO UPDATE SET price = excluded.price, day = excluded.day",
            )?;
            let mut daily = change.prepare(
                "INSERT INTO daily VALUES (?1, ?2, ?3, ?4, ?4, ?5)
                 ON CONFLICT DO UPDATE SET low = min(low, excluded.low), high = max(high, excluded.high),
                     quantity = max(quantity, excluded.quantity)",
            )?;
            for (key, offer) in offers {
                price.execute(params![id, key.item, key.bonus.unwrap_or(0), offer.price, day])?;
                if key.bonus.is_none() {
                    daily.execute(params![id, day, key.item, offer.price, offer.quantity])?;
                }
            }
        }
        change.execute(
            "INSERT INTO list VALUES (?, ?, ?) ON CONFLICT DO UPDATE SET modified = excluded.modified",
            params![id, kind as i64, modified],
        )?;
        change
            .execute("INSERT INTO house (market, marked) VALUES (?, 1) ON CONFLICT DO UPDATE SET marked = 1", [id])?;
        change.commit()?;
        Ok(true)
    }

    /// Deletes everything older than 30 days. Also marks every house whose files were built on an
    /// earlier day, because they may contain a day that should no longer be published.
    pub fn expire(&mut self, today: u32) -> Result<()> {
        let oldest = (today + 1).saturating_sub(KEEP_DAYS);
        let change = self.db.transaction()?;
        for market in markets() {
            change.execute("DELETE FROM daily WHERE market = ? AND day < ?", params![market.id(), oldest])?;
        }
        change.execute("DELETE FROM price WHERE day < ?", [oldest])?;
        change.execute("UPDATE house SET marked = 1 WHERE built < ?", [today])?;
        change.commit()?;
        Ok(())
    }

    /// Marks every house, for when the published folder is gone.
    pub fn mark_all(&mut self) -> Result<()> {
        self.db.execute("UPDATE house SET marked = 1", [])?;
        Ok(())
    }

    /// The houses that need new files.
    pub fn marked(&self) -> Result<Vec<Market>> {
        let mut statement = self.db.prepare("SELECT market FROM house WHERE marked")?;
        let ids = statement.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(markets().filter(|market| ids.contains(&market.id())).collect())
    }
}

/// Rows of the `price` table: key, price and last seen day.
pub type PriceRow = (Key, u64, u32);
/// Rows of the `daily` table: day, item and prices.
pub type DailyRow = (u32, u32, Daily);

/// What the manifest says about one house.
#[derive(Clone, Debug)]
pub struct Entry {
    pub snapshot: u64,
    pub current: String,
    pub history: String,
}

/// Reading prices to publish, and keeping track of the published files.
impl Store {
    /// The time of the newer of a house's two lists.
    pub fn snapshot(&self, market: Market) -> Result<Option<u64>> {
        let sql = "SELECT max(modified) FROM list WHERE market = ?";
        Ok(self.db.query_row(sql, [market.id()], |row| row.get(0))?)
    }

    /// Current prices last seen on `from` or later.
    pub fn prices(&self, market: Market, from: u32) -> Result<Vec<PriceRow>> {
        let mut statement =
            self.db.prepare("SELECT item, bonus, price, day FROM price WHERE market = ? AND day >= ?")?;
        let rows = statement.query_map([market.id(), from.into()], |row| {
            let bonus = Some(row.get(1)?).filter(|bonus| *bonus != 0);
            Ok((Key { item: row.get(0)?, bonus }, row.get(2)?, row.get(3)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Daily rows on `from` or later, newest day first.
    pub fn daily(&self, market: Market, from: u32) -> Result<Vec<DailyRow>> {
        let mut statement = self.db.prepare(
            "SELECT day, item, low, high, quantity FROM daily WHERE market = ? AND day >= ? ORDER BY day DESC, item",
        )?;
        let rows = statement.query_map([market.id(), from.into()], |row| {
            Ok((row.get(0)?, row.get(1)?, Daily { low: row.get(2)?, high: row.get(3)?, quantity: row.get(4)? }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The houses in the published manifest.
    pub fn published(&self) -> Result<Vec<(Market, Entry)>> {
        let mut statement = self.db.prepare("SELECT snapshot, current, history FROM house WHERE market = ?")?;
        let mut published = Vec::new();
        for market in markets() {
            let entry = statement
                .query_row([market.id()], |row| {
                    let (snapshot, current, history): (Option<_>, Option<_>, Option<_>) =
                        (row.get(0)?, row.get(1)?, row.get(2)?);
                    Ok(snapshot.zip(current).zip(history))
                })
                .optional()?
                .flatten();
            if let Some(((snapshot, current), history)) = entry {
                published.push((market, Entry { snapshot, current, history }));
            }
        }
        Ok(published)
    }

    /// Notes files that are about to be written, so they are deleted even if this run never finishes.
    /// Until the manifest names them, they count as replaced.
    pub fn note_files(&mut self, paths: &[&str], now: u64) -> Result<()> {
        let change = self.db.transaction()?;
        for path in paths {
            change.execute(
                "INSERT INTO file VALUES (?, ?, ?) ON CONFLICT DO UPDATE SET built = excluded.built",
                params![path, day(now), now],
            )?;
        }
        change.commit()?;
        Ok(())
    }

    /// Notes that the manifest on disk names these files, so they do not count as replaced.
    pub fn note_in_use(&mut self, paths: &[&str]) -> Result<()> {
        let change = self.db.transaction()?;
        for path in paths {
            change.execute("UPDATE file SET replaced = NULL WHERE path = ? AND replaced NOT NULL", [path])?;
        }
        change.commit()?;
        Ok(())
    }

    /// Records a published manifest: these houses have new entries (or none, without prices) and are
    /// no longer marked. Files that are no longer in use count as replaced from now on.
    pub fn finish(&mut self, houses: &[(Market, Option<Entry>)], now: u64) -> Result<()> {
        let change = self.db.transaction()?;
        for (market, entry) in houses {
            let entry = entry.as_ref();
            change.execute(
                "UPDATE house SET marked = 0, built = ?, snapshot = ?, current = ?, history = ? WHERE market = ?",
                params![
                    day(now),
                    entry.map(|e| e.snapshot),
                    entry.map(|e| &e.current),
                    entry.map(|e| &e.history),
                    market.id()
                ],
            )?;
        }
        let used =
            "(SELECT current FROM house WHERE current NOT NULL UNION SELECT history FROM house WHERE history NOT NULL)";
        change
            .execute(&format!("UPDATE file SET replaced = ? WHERE replaced IS NULL AND path NOT IN {used}"), [now])?;
        change.commit()?;
        Ok(())
    }

    /// Files that were replaced at `before` or earlier, or that are replaced and were built on
    /// `built` or earlier.
    pub fn replaced_files(&self, before: u64, built: u32) -> Result<Vec<String>> {
        let sql = "SELECT path FROM file WHERE replaced <= ? OR (replaced NOT NULL AND built <= ?)";
        let mut statement = self.db.prepare(sql)?;
        let rows = statement.query_map(params![before, built], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn forget_file(&mut self, path: &str) -> Result<()> {
        self.db.execute("DELETE FROM file WHERE path = ?", [path])?;
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::reduce::Offer;

    pub const HOUR: u64 = 3600;
    /// Midnight UTC at the start of a day.
    pub fn midnight(day: u32) -> u64 {
        1_577_836_800 + u64::from(day) * 86_400
    }

    pub fn market(region: Region, id: u32) -> Market {
        markets().find(|m| m.region == region && m.house.id == id).unwrap()
    }

    pub fn offers(rows: &[(&str, u64, u64)]) -> Reduced {
        let offers = rows
            .iter()
            .map(|(key, price, quantity)| (key.parse::<Key>().unwrap(), Offer { price: *price, quantity: *quantity }));
        Reduced { offers: offers.collect(), ..Default::default() }
    }

    fn query(store: &Store, sql: &str) -> Vec<String> {
        let mut statement = store.db.prepare(sql).unwrap();
        let columns = statement.column_count();
        let rows = statement.query_map([], |row| {
            Ok((0..columns).map(|i| row.get::<_, i64>(i).unwrap().to_string()).collect::<Vec<_>>().join(" "))
        });
        rows.unwrap().map(|row| row.unwrap()).collect()
    }
    impl Store {
        pub fn oldest_day(&self) -> Result<Option<u32>> {
            let sql = "SELECT min(day) FROM (SELECT day FROM daily UNION ALL SELECT day FROM price)";
            Ok(self.db.query_row(sql, [], |row| row.get(0))?)
        }
    }

    fn prices(store: &Store) -> Vec<String> {
        query(store, "SELECT item, bonus, price, day FROM price ORDER BY market, item, bonus")
    }
    fn daily(store: &Store) -> Vec<String> {
        query(store, "SELECT day, item, low, high, quantity FROM daily ORDER BY market, day, item")
    }

    fn new_store() -> Store {
        Store::new(Connection::open_in_memory().unwrap()).unwrap()
    }

    #[test]
    fn a_day_of_snapshots_becomes_one_daily_row() {
        let (mut store, horde) = (new_store(), market(Region::Us, 113));
        let start = midnight(2540);
        for (hour, price, quantity) in [(0, 100, 10), (1, 90, 50), (23, 120, 20)] {
            let list = offers(&[("2589", price, quantity)]);
            assert!(store.save(horde, Kind::Commodities, start + hour * HOUR, &list).unwrap());
        }
        assert_eq!(prices(&store), ["2589 0 120 2540"]);
        assert_eq!(daily(&store), ["2540 2589 90 120 50"]);

        store.save(horde, Kind::Commodities, midnight(2541), &offers(&[("2589", 95, 5)])).unwrap();
        assert_eq!(prices(&store), ["2589 0 95 2541"]);
        assert_eq!(daily(&store), ["2540 2589 90 120 50", "2541 2589 95 95 5"]);
    }

    #[test]
    fn unlisted_items_keep_their_last_price_and_day() {
        let (mut store, horde) = (new_store(), market(Region::Us, 113));
        store.save(horde, Kind::Commodities, midnight(2540), &offers(&[("1", 5, 1), ("2", 6, 1)])).unwrap();
        store.save(horde, Kind::Commodities, midnight(2542), &offers(&[("2", 7, 1)])).unwrap();
        assert_eq!(prices(&store), ["1 0 5 2540", "2 0 7 2542"]);
    }

    #[test]
    fn suffixed_gear_has_a_price_but_no_daily_rows() {
        let (mut store, horde) = (new_store(), market(Region::Us, 113));
        let list = offers(&[("15231", 400, 2), ("15231:12721", 900, 1)]);
        store.save(horde, Kind::Auctions, midnight(2540), &list).unwrap();
        assert_eq!(prices(&store), ["15231 0 400 2540", "15231 12721 900 2540"]);
        assert_eq!(daily(&store), ["2540 15231 400 400 2"]);
    }

    #[test]
    fn houses_regions_and_lists_are_kept_apart() {
        let mut store = new_store();
        let time = midnight(2540);
        for (region, id, kind, price) in [
            (Region::Us, 113, Kind::Auctions, 1),
            (Region::Us, 113, Kind::Commodities, 2),
            (Region::Us, 110, Kind::Auctions, 3),
            (Region::Eu, 113, Kind::Auctions, 4),
        ] {
            assert_eq!(store.modified(market(region, id), kind).unwrap(), None);
            let key = price.to_string();
            assert!(store.save(market(region, id), kind, time, &offers(&[(&key, price, 1)])).unwrap());
            assert_eq!(store.modified(market(region, id), kind).unwrap(), Some(time));
        }
        assert_eq!(prices(&store).len(), 4);
        assert_eq!(store.marked().unwrap().len(), 3);
    }

    #[test]
    fn only_a_newer_list_changes_anything() {
        let (mut store, horde) = (new_store(), market(Region::Us, 113));
        let time = midnight(2540) + HOUR;
        store.save(horde, Kind::Commodities, time, &offers(&[("1", 5, 1)])).unwrap();
        for old in [time, time - 1, midnight(2539)] {
            assert!(!store.save(horde, Kind::Commodities, old, &offers(&[("1", 9, 9), ("2", 9, 9)])).unwrap());
        }
        assert_eq!(prices(&store), ["1 0 5 2540"]);
        assert_eq!(daily(&store), ["2540 1 5 5 1"]);
        assert_eq!(store.modified(horde, Kind::Commodities).unwrap(), Some(time));
    }

    #[test]
    fn large_prices_and_quantities_fit() {
        let (mut store, horde) = (new_store(), market(Region::Us, 113));
        store.save(horde, Kind::Auctions, midnight(2540), &offers(&[("1", 99_999_999_999, 5_000_000_000)])).unwrap();
        assert_eq!(daily(&store), ["2540 1 99999999999 99999999999 5000000000"]);
    }

    #[test]
    fn thirty_days_are_kept() {
        let (mut store, horde) = (new_store(), market(Region::Us, 113));
        for day in 2500..2540 {
            let key = (day - 2000).to_string();
            let list = offers(&[("1", u64::from(day), 1), (&key, 1, 1), ("15231:12721", 1, 1)]);
            store.save(horde, Kind::Auctions, midnight(day), &list).unwrap();
        }
        store.save(market(Region::Eu, 110), Kind::Auctions, midnight(2509), &offers(&[("7", 1, 1)])).unwrap();
        store.expire(2539).unwrap();
        assert_eq!(query(&store, "SELECT min(day), max(day), count(DISTINCT day) FROM daily"), ["2510 2539 30"]);
        assert_eq!(query(&store, "SELECT min(day), count(*) FROM price"), ["2510 32"]);
        store.expire(2569).unwrap();
        assert_eq!(daily(&store).len() + prices(&store).len(), 0);
        // The list times stay, so data that has expired is not processed again.
        assert_eq!(store.modified(horde, Kind::Auctions).unwrap(), Some(midnight(2539)));
    }

    #[test]
    fn the_database_survives_being_reopened() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("prices.sqlite");
        let horde = market(Region::Us, 113);
        let mut store = Store::open(&path).unwrap();
        store.save(horde, Kind::Auctions, midnight(2540), &offers(&[("1", 5, 1)])).unwrap();
        drop(store);
        assert_eq!(prices(&Store::open(&path).unwrap()), ["1 0 5 2540"]);

        Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(Store::open(&path).err().unwrap().to_string().contains("newer version"));
    }
}
