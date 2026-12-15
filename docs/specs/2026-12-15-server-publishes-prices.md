# Phase 2: the server collects prices and publishes them to a folder

## Problem statement

The addon from Phase 1 can show any price it is given, but so far it only has hand-written ones. Importator needs current prices for every auction house in the EU and US, in a form the tray app can download in Phase 3.

Blizzard's auction API only gives the listings as they are now: 28 MB compressed across all houses, with no history. Something has to collect them regularly, reduce them to one price per item, remember the past days and write small files.

The server collects for everyone, so it must keep working unattended. A failed download or a crash must never publish wrong or half-written prices.

## Approach

`importer-server` is a Rust program that does one pass and exits. A systemd timer starts it every 5 minutes. It keeps its state in SQLite and writes the published files to a local folder; uploading them is Phase 5.

### What the API check found

Checked against the live API on 15 December 2026. This replaces the player reports in DESIGN.md.

| Fact | Result |
|---|---|
| Houses | The 15 known IDs in each region. 12 per region hold auctions; the Hardcore ones (112, 115, 118) are empty and have no `auctions` field. |
| Rulesets | 1, 2, 3 and 15 exist. 4 (Hardcore) returns 404. House 125 had identical auctions through all four. |
| Lists | Each house has separate auction and commodity lists, and no item was in both lists of a house. |
| Auctions | All 1,510,068 had quantity 1. 63 were bid-only. |
| Suffixes | `bonus_lists` held one suffix ID or nothing. All 122 IDs seen are suffixes. |
| Prices | Up to 99,999,999,999 copper, which does not fit in 32 bits. |
| Only if changed | `If-Modified-Since` returns an empty 304. `HEAD` requests return 404. |
| Size | 255 MB of JSON in total, 28 MB compressed. The largest list is 19.6 MB. |
| PvP houses | US house 113 is PvP Horde: 91% of 7,184 items scanned in game the same day had exactly the same price. Every other house matched about 3%. |
| RP houses | 119–121 as RP and 123–125 as RP-PvP comes from one forum post and is not confirmed. |

### One run

1. Take a lock. If another run holds it, exit without changing anything.
2. Delete everything that has expired (see "Keeping data for 30 days") and mark the houses whose files still contain it. This comes first, so it happens even when Blizzard's API is down.
3. Log in, then ask for both lists of all 30 houses, one at a time, each with the `Last-Modified` time of the copy already processed. Unchanged lists cost one empty reply.
4. Reduce each changed list to prices and save them, together with the list's new `Last-Modified` time, in one database transaction. The same transaction marks the house as needing new files.
5. Write new files for every marked house, then the manifest, then clear the marks. A run that is killed partway leaves the marks in place, so the next run finishes the job.
6. Delete file versions that were replaced more than 24 hours ago. This also happens at the start of a run, so a full disk can recover.
7. Log one summary line and exit with 0, or with 1 if any house could not be checked.

That is about 63 requests a run and 760 an hour. Blizzard allows 36,000.

**When something fails:** a house whose download fails, times out, has no `Last-Modified` or is not valid JSON keeps its previous data, and the run continues with the next house. A refused login or a "too many requests" reply ends the downloads for that run. Nothing is retried within a run, because the next one is 5 minutes away. The downloads get 75 seconds per region, so a server that accepts requests but never answers cannot use up the run or hold up the other region. Whatever arrived by then is still published. A list with impossibly large numbers, or a time more than an hour in the future, counts as a failed download. A list that is not newer than the one already processed is ignored.

The run also reads each region's house list and logs a warning if a house appears that the program does not know.

### Reducing a list to prices

- The unit price is `unit_price` for commodities, and `buyout` divided by quantity, rounded up, for auctions. Entries without either are ignored.
- Each item ID gets its lowest unit price and total quantity. For suffixed gear this covers all versions together, which is what the addon's data format expects.
- Suffixed gear also gets its own price under `itemID:bonusID`.

**Suffix IDs:** the game uses several bonus IDs for the same suffix name. There are 344 IDs for 49 names, and Auctionator knows 52 of them. The server stores each price under the lowest ID with that name, which Auctionator always knows. Checked against in-game scans, 98% of 23,421 suffixed prices matched exactly, including 1,324 of 1,345 that use an ID Auctionator does not list.

The ID table is a file in the repo, built by a small script from the game's own data tables as published by wago.tools. It does not come from Auctionator. A bonus ID missing from the table is logged, and that auction counts only towards the plain item.

### What is stored

- **Current price** per house and key: the lowest price in the latest list that contained it, and the day it was last seen.
- **Daily row** per house, item and UTC day: the lowest and highest of the day's lowest prices, and the largest quantity. Plain items only. With 121,968 plain items listed across all houses today, 30 days come to about 4 million rows.

The day comes from the list's `Last-Modified` time. Days are whole UTC days since 1 January 2020, as in the addon's data format.

### Published files

```
public/v1/manifest.json
public/v1/us/113/current-<hash>.json
public/v1/us/113/history-<hash>.json
```

The hash is taken from the file's contents. A file is therefore never changed after it is written, and writing the same data twice gives the same file.

```js
// manifest.json: every house that has prices
{ "format": 1, "source": "Blizzard Entertainment Game Data API", "houses": [
  { "region": "US", "id": 113, "ruleset": "PvP", "faction": "Horde", "snapshot": 1797344986,
    "current": "us/113/current-<hash>.json", "history": "us/113/history-<hash>.json" } ] }

// current: [price, last seen day], plus [low, high, quantity] for plain items seen on "day"
{ "format": 1, "region": "US", "id": 113, "snapshot": 1797344986, "day": 2540, "items": {
  "2589": [98, 2540, 95, 110, 340],
  "19726": [51000, 2535],
  "15231:12721": [41000, 2540] } }

// history: plain items, newest first, starting on "day"; null is a day the item was not seen
{ "format": 1, "region": "US", "id": 113, "day": 2539, "items": {
  "2589": [[90, 104, 512], null, [88, 101, 420]] } }
```

`snapshot` is the newer of the house's two list times, and `day` in the current file is its day. The addon turns the file's days into local ones based on `snapshot`, so the two have to agree. The history file starts on the day before that, so it normally changes once a day. Ruleset and faction names are the ones the addon already uses.

Every file is written under a temporary name and then renamed, and the manifest goes last. Anyone reading the folder always finds complete files. Measured today, the current files of all 24 houses come to 7.4 MB, or 2.2 MB compressed.

### Keeping data for 30 days

The database keeps today and the 29 days before it. Published files keep only 28 days including today, because a replaced file stays available for another 24 hours and must not pass 30 days while it waits. If the server was off for a few days, replaced files that are too old are deleted at once. Auctionator uses 21 days by default, so nothing visible is lost. Items not seen within those limits are removed completely.

### Running it

The repo gains a Rust workspace with two packages: the file format types, which the tray app will share, and the server. It also gets a systemd service and timer, with instructions for installing them.

The server reads the API key from `~/.config/importator/blizzard.env` and keeps its database and `public` folder in `~/.local/share/importator/`. Both locations can be changed with options.

### Rejected alternatives

- **An always-running program.** It would not need a timer, but would have to handle hangs, sleep and reconnecting itself, and would still need something to restart it.
- **Keeping every raw download** so prices could be recalculated later. It would take about 20 GB for 30 days, and nothing needs it.
- **Daily history for suffixed gear.** The addon cannot use it yet because of file size and memory, and it would nearly triple the daily rows. If that changes, the history fills up within 30 days.
- **Publishing suffix bonus IDs as Blizzard sends them.** The addon would skip every ID that Auctionator does not list.
- **One file per house.** Every snapshot would make each player download the full history again.

## Scope boundaries

- **No uploading, domain or caching.** That is Phase 5. So are compression, the permanent machine and the alert for stale prices.
- **No tray app and no `Data.lua`.** That is Phase 3.
- **No changes to the addon.**
- **No market values, averages or sale rates,** only the lowest price, as in the rest of the design.
- **No KR or TW.**
- **No Blizzard responses in the repo.** Tests use made-up data, because the API terms limit how long real data may be kept.
- **No filtering of odd prices.** The lowest listing is the price, even if it is a joke listing, as with a normal scan.
- **I don't install the timer.** You run the documented commands, or ask me to.

## Acceptance criteria

Automated, against a fake API server and an adjustable clock:

1. A made-up house gives the expected prices and quantities. This covers bid-only auctions, quantities above 1, prices above 32 bits, a plain item, two bonus IDs with the same suffix name, and an unknown bonus ID.
2. An unchanged list leaves the database and folder untouched. So does a list with an older `Last-Modified` time.
3. Several snapshots in one day give one daily row with the right low, high and quantity. A snapshot after midnight UTC starts a new row. An item that is no longer listed keeps its last price and day.
4. When one house returns an error, times out or sends broken JSON, the others are still published, its own data is unchanged, and the exit code is 1. The next good run recovers.
5. A run stopped after saving, or between writing files and the manifest, is completed by the next run, with the same result as an uninterrupted one. At every step, each file named in the manifest exists and is complete.
6. The addon's data format entry for a plain item, a suffixed item and an item not listed today can be rebuilt from the published files alone.
7. With the clock moved forward a day at a time and the API unreachable, neither the database nor any published file ever holds data older than 30 days.
8. Replaced files stay for 24 hours and are then deleted. Files the server did not create are never deleted.
9. A second run started during the first exits without changing anything.
10. The client secret and access token never appear in the log, database or published files. A missing or incomplete key file gives a clear message before any request is made.

Live, on this PC:

11. A first run with an empty database publishes all 24 populated houses in under 4 minutes.
12. For US PvP Horde, at least 80% of plain items that you scanned on the same day have exactly the published price, and no other house reaches 20%. The comparison only reads Auctionator's saved file.
13. Over 48 hours with the PC awake, runs are never more than 15 minutes apart, and every snapshot Blizzard releases is published within 10 minutes. Both are read from the log.
14. The busiest hour of those 48 uses fewer than 1,000 requests.
15. The update times seen in those 48 hours are recorded in DESIGN.md.

## Open questions

- **How often do snapshots change?** A check every 2 minutes is running now. At 15:54 UTC the EU data was from 15:03 and the US data from 14:29, so the US gap is already over 80 minutes. The 5-minute timer works either way. Criterion 15 settles it.
- **Are the RP labels the right way round?** They are used as they are for now. Someone compares a few prices on an RP character before the public release. A wrong label is a one-line fix.
- **What happens to suffix IDs after a game patch?** New ones are logged and need the table rebuilt. If that turns out to happen often, it could be automated in Phase 5.
