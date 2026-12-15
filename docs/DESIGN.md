# Importator: design

## Overview

Importator gives Auctionator on WoW: Forever up-to-date prices without the player having to scan. It takes Blizzard's auction snapshots for every Forever auction house, publishes them as small files, and has an addon answer Auctionator's price lookups from them. Auctionator's tooltips, selling tab and API then behave as if it had scanned recently.

It is for any Forever player in the EU or US who uses Auctionator. One hosted instance serves everyone; players install a tray app and an addon.

It should exist because nothing available does this combination:

- Auctionator only knows what the player has scanned, and only for the ruleset and faction they scanned on.
- Auctionator keeps one price per item for each ruleset and faction, so a scan at Blackwater (the neutral house) overwrites the faction's prices.
- ForeverProfiteer delivers hourly prices through a desktop app, but to its own addon. Its Auctionator stand-in only runs when Auctionator is not installed.
- BlackwaterForever separates Blackwater from faction prices, but only for prices the player scanned.

## Goals and non-goals

**Goals**

- Cover every Forever auction house in the EU and US: Alliance, Horde and Blackwater for each of the five rulesets.
- Auctionator reports a price for anything in the snapshot data, through its normal tooltips, selling tab and API. Items not listed right now show their last seen price and its age.
- Other addons that use Auctionator's prices see ours too, whether they call its API or read its live price table directly.
- The newest price wins. A live scan from this session beats an older snapshot; a newer snapshot beats an old scan.
- Prices follow the open auction house: Blackwater prices while a Blackwater auctioneer is open, faction prices the rest of the time. Tooltips show both.
- Importator never writes snapshot prices to Auctionator's saved data, on disk or in memory. It also keeps the player's own Blackwater scans out of that data.
- The tray app never reads or writes anything under `WTF/`.
- Hosting stays within Cloudflare's free tier, apart from one small always-on machine for the poller.

**Non-goals**

- Any addon window, options panel or slash command. The only visible change is in tooltips.
- A public Importator API. Other addons get the prices through Auctionator's API.
- Sale rates, deal finding, market values or crafting profit.
- A website, user accounts or a query API.
- KR and TW, retail, and the Classic versions.
- Hour-by-hour history. Auctionator's history works in days, so days are what we keep.
- Price history longer than 30 days, which Blizzard's API terms rule out.

## Architecture

```
Blizzard API ──hourly──> importer-server ──upload──> Cloudflare R2 + CDN
                         (poller + SQLite)                   │
                                                      JSON over HTTPS
                                                             ▼
Auctionator <──answers lookups── Importator <──reads── Importator_Data/Data.lua <──writes── importer-tray
```

### What we know about the API

Blizzard has not documented the Forever auction API. These facts were checked against the live API on 15 December 2026; the [Phase 2 spec](specs/2026-12-15-server-publishes-prices.md) has the details.

- Forever has no connected realms. Houses sit under a ruleset in the `dynamic-forever-{eu,us}` namespaces.
- Every ruleset lists the same 15 houses with the same auctions, so each house is fetched once, through any valid ruleset.
- Each house has two lists: `/data/wow/ruleset/{id}/auctions/{house}` and the same path plus `/commodities`. The largest is about 20 MB, or 2 MB compressed.
- The API can be asked to send a list only if it changed.

| Ruleset | Alliance | Horde | Blackwater |
|---|---|---|---|
| PvP | 110 | 113 | 116 |
| Normal | 111 | 114 | 117 |
| Hardcore | 112 | 115 | 118 |
| RP | 119 | 120 | 121 |
| RP-PvP | 123 | 124 | 125 |

US house 113 is confirmed as PvP Horde by in-game scans. The RP and RP-PvP rows come from [one forum post](https://us.forums.blizzard.com/en/blizzard/t/wow-forever-auction-api-what-do-the-5-sets-of-auction-house/60822) and could be the wrong way round. The Hardcore houses are empty. They are polled like the others, so they start working when they fill up.

### importer-server

A Rust program on one Linux machine, started every 5 minutes by a timer. Each run does one pass and exits. It accepts no inbound connections, so it can sit behind a home router.

1. Fetches both lists for all 30 houses (15 per region), skipping any that have not changed.
2. Reduces each house to a lowest unit price and total quantity per key. A key is an item ID, or an item ID plus a suffix bonus ID for "of the Monkey"-style gear. Several bonus IDs can share a suffix name; the lowest one is used, because Auctionator does not know them all. Bid-only auctions are ignored.
3. Updates SQLite: the current price per key, and for plain items one row per day with the low, high and largest quantity seen. These are the three values Auctionator keeps in its own history.
4. Deletes anything older than 30 days.
5. Uploads the new files, then the manifest that points to them.

Published files:

| File | Contents | Changes |
|---|---|---|
| `v1/manifest.json` | Every house with its region, ruleset, faction, snapshot time and file names | Every snapshot |
| `v1/{region}/{house}/current-*.json` | Current price and the day it was last seen, plus today's low, high and quantity for plain items | Every snapshot |
| `v1/{region}/{house}/history-*.json` | Daily low, high and quantity of plain items for past days | Once a day |

Each version of a house file gets a new name, so it can be cached indefinitely and nothing needs purging. Old versions are deleted after a day.

### importer-tray

A Rust app with a tray icon and menu and no main window. The player picks their `_forever_` folder, region and rulesets, and can have it start with the computer. About once an hour, at a random offset, it downloads the manifest and any changed files for those houses. It then writes the data addon. Problems only show in the icon and the menu's status line.

- It writes only `Interface/AddOns/Importator_Data/`, and only two files there: the TOC and `Data.lua`. It refuses to write if that path resolves anywhere else, for example through a symlink.
- `Data.lua` assigns one table to `IMPORTATOR_DATA`. Each house's prices sit in their own function, because Lua 5.1 limits how many distinct values one function can hold. The tray builds the file from parsed numbers and checked keys, never from text the server supplied.
- It writes to a temporary file and renames it, so the game never loads half a file.
- `Data.lua` holds 21 days. Without a successful update, the app empties it on the tenth day, when its oldest prices turn 30 days old.
- The game picks up a changed `Data.lua` on `/reload`, without a restart (checked in Phase 1).

The tray uses the `tray-icon` crate with its `ksni` option on Linux, which talks to the desktop over D-Bus and avoids GTK. That makes a fully static Linux build realistic. Windows gets a single `.exe`. On macOS, a single binary that links only system frameworks is the closest equivalent.

### Importator (the addon)

It depends on Auctionator and loads `Importator_Data` first when present. Auctionator creates its price database during `PLAYER_LOGIN`; Importator hooks the end of that step, picks its houses and attaches itself.

- **Picking houses:** it uses the game's ruleset flags, the character's faction and the region. It does not use realm names, because ForeverProfiteer's code notes that most Forever installs report none. References to other houses are dropped to free memory.
- **Supplying prices:** at login it builds a merged copy of Auctionator's price table, in Auctionator's own layout, and points the live `Auctionator.Database` object at that copy. Auctionator's own code then answers every lookup. The merge never changes the table Auctionator saves.
- **Real scans:** prices Auctionator records are written to both tables, so the player's own scans are still saved.
- **Deciding what is newest:** the price from the later day wins, and the snapshot wins within the same day. Anything scanned after login replaces the merged price immediately.
- **Blackwater reads:** a second merged table holds Blackwater prices. Importator switches to it while a Blackwater auctioneer is open and back when the window closes.
- **Blackwater scans:** prices saved while a Blackwater auctioneer is the last one opened go to Importator's own saved data instead of Auctionator's. This outlasts the window, because Auctionator keeps processing a scan after it closes. If BlackwaterForever is loaded, it already does this, so Importator leaves it alone.
- **Suffixes:** Auctionator numbers suffixes itself and has two numbers for some, such as "of Intellect". Importator matches them by suffix name at runtime, using Auctionator's own tables.
- **Failing safely:** these are Auctionator internals and can change. If a method it needs is missing, Importator prints one chat line and does nothing else.

### Size and cost

| Quantity | Estimate | Basis |
|---|---|---|
| Keys for one busy ruleset in one region | about 75,000 listed at once | Counted in the live EU data |
| `Data.lua` for one ruleset | 20 MB budget | That file is 17.6 MB and the client loads it |
| Addon memory | about 32 MB per merged house | Prototype, with 21 days of history for plain items and one day for suffixed gear |
| Daily rows in SQLite | about 4 million | 121,968 plain items listed across all houses, 30 days |
| R2 writes | about 23,000 a month | Free tier allows 1 million |
| R2 reads per always-on tray app | about 3,000 a month | Free tier allows 10 million, so roughly 3,300 users before any CDN caching |

### Key decisions

**Publish files instead of running a query API.** Players never reach our database, so a traffic spike only hits cached files. If the poller is down, the last files stay available.
*Rejected: a live query API.* It allows smaller downloads and open-ended queries, but needs rate limiting and monitoring from day one, and no goal needs it. It could be added later on the same database.
*Rejected: having the server generate the Lua file.* The tray would be simpler, but a compromised server could run code in every player's game client.

**Host files on Cloudflare R2, and run the poller elsewhere.** R2's free tier covers the traffic and has no bandwidth charge.
*Rejected: running the poller on Workers' free plan.* Each run gets [10 ms of CPU](https://developers.cloudflare.com/workers/platform/limits/). Parsing and reducing one synthetic 11 MB house took about 35 ms on a fast desktop CPU. D1, Cloudflare's SQLite service, also allows only [100,000 row writes a day](https://developers.cloudflare.com/d1/platform/pricing/) for free, which one busy ruleset would use in a single snapshot.

**Start the server from a timer instead of keeping it running.** A crash, hang or reboot cannot leave it stuck, because the next run starts fresh. Running it by hand does exactly the same thing.
*Rejected: an always-running program.* It would have to handle hangs, sleep and reconnecting itself, and would still need something to restart it.

**Give Auctionator a merged copy of its price table.** Every reader sees the prices, including addons that skip Auctionator's API, and the saved table stays clean. The cost is about 32 MB per house and a short merge at login.
*Rejected: intercepting each price lookup.* It uses less memory, but addons that read the live table directly would miss our prices, and we would have to rewrite Auctionator's age, average and history code.
*Rejected: calling Auctionator's `SetPrice` for each price.* It is simple, but the prices would be saved in Auctionator's file, which is the corruption this project must avoid.
*Rejected: editing `SavedVariables/Auctionator.lua` from the tray.* The game overwrites that file at logout.

**Keep prices in a separate `Importator_Data` addon.** The tray owns the whole folder, so addon managers cannot wipe the prices when they update Importator.
*Rejected: a data file inside the Importator folder,* for that reason.

**Rust for both programs, in one workspace.** They share the file format types, so the two ends cannot drift apart.
*Rejected: Electron or Tauri for the tray.* A menu and a folder picker do not need a web view.

**Follow Blizzard's [API terms](https://www.blizzard.com/en-us/legal/a2989b50-5f16-43b1-abec-2ae17cc09dd6/blizzard-developer-api-terms-of-use).** Data is kept for at most 30 days. The terms do not say whether daily summaries count, so we assume they do. Auctionator uses 21 days by default, so little is lost. The API key stays on the poller machine, nothing is sold or paywalled, and the tray, addon and README credit Blizzard as the source without implying endorsement.

**License everything as GPL-3.0-or-later.** This covers the server, tray app and addon. BlackwaterForever is GPL-3.0-only, so copying its code would remove the "or later" option for the combined addon. We use the same idea but write our own code.

## Phased plan

### Phase 1: Addon answers from a hand-made file (`done`)

**Goal:** prove that Auctionator can be fed without touching its saved data. This is the riskiest assumption, and it needs no server.

**Deliverables:** the Importator addon with faction prices only, a small hand-written `Importator_Data`, and tests that run outside the game.

**Done when:**
- An item Auctionator has never seen shows the hand-written price in its tooltip and through `Auctionator.API.v1`.
- Scanning that item live replaces the price immediately.
- After a session with no scans, the decoded contents of Auctionator's saved price table are unchanged.
- We know whether `/reload` picks up a changed `Data.lua` or a restart is needed.

### Phase 2: Server collects and publishes to a folder (`in progress`)

**Goal:** real prices for every house, written to a local folder.

**Deliverables:** a recorded check of the API facts above, then importer-server with polling, SQLite, 30-day deletion and file output.

**Done when:**
- It runs for 48 hours unattended and publishes every populated EU and US house.
- For at least one ruleset, the prices of several common items match the in-game auction house, which confirms the house mapping.
- A test with a shifted clock shows that nothing older than 30 days remains.

The last two are met. The 48-hour run started on 15 December 2026 at 16:47 UTC and continues alongside Phase 3. Its log also answers how often snapshots change.

### Phase 3: Tray app connects the two (`in progress`)

**Goal:** real prices in the game with no manual steps.

**Deliverables:** importer-tray for Linux and Windows, reading from a locally served copy of the Phase 2 files.

**Done when:**
- On a clean setup on Linux, choosing a folder, region and ruleset leads to real prices in Auctionator's tooltips. The Windows version does the same under Wine.
- Tests show it refuses to write outside `Importator_Data`, including through a symlink.
- Malformed or hostile JSON never produces a `Data.lua` containing anything but the expected table.

### Phase 4: Blackwater (`not started`)

**Goal:** the two markets stay separate everywhere in Auctionator.

**Deliverables:** Blackwater reads, scan diversion and the second tooltip line.

**Done when:**
- The selling tab suggests Blackwater prices at a Blackwater auctioneer and faction prices at a faction one.
- Tooltips show both prices wherever the player is.
- A full scan at Blackwater leaves Auctionator's saved faction prices unchanged, even if the window is closed midway.
- It works with and without BlackwaterForever installed.

### Phase 5: Public release (`not started`)

**Goal:** a stranger can install it and it works.

**Deliverables:** R2 hosting on a custom domain with caching, the poller running on its permanent machine with an alert when snapshots go stale, automated builds for Linux, Windows and macOS, a check on a real Windows PC (Wine can't open the icon's menu, and the folder picker and virus scanners are untested there), an addon package, and install instructions with Blizzard attribution.

**Done when:**
- Someone who has not seen the project gets prices in game using only the README.
- A week of real use stays inside the free tier.
- Stopping the poller triggers the alert and breaks nothing for players.

## Open questions

- **Where does the poller run permanently?** Phase 2 uses the developer's PC. After that it needs an always-on Linux machine with outbound internet. A home machine is free; a small VPS is more dependable. Needed by Phase 5.
- **Are the RP and RP-PvP houses the right way round?** Compare a few prices on an RP character before the public release.
- **Which domain?** R2 needs a custom domain on the same Cloudflare account for production use and caching. JSON caching also needs to be switched on with a cache rule. Needed by Phase 5.
- **How often do snapshots really change?** "Hourly" is an assumption for Forever. Phase 2 measures it.
- **What should tooltips show when BlackwaterForever is also loaded?** It draws its own Blackwater line from scanned prices. The starting point is to add ours as a separate line showing the snapshot's age. Phase 4 decides.
- **Can suffixed gear have daily history?** Suffixes are most of the keys. With them, a test file for one ruleset grew from 8 MB to 29 MB, over the budget, and memory from 34 MB to 87 MB per house. Until that is solved they have a price and its age, but only one day of history.
- **Do Blizzard's addon rules affect this?** The policy page could not be loaded while writing this. Check it before Phase 5.
- **Are unsigned builds acceptable?** Windows and macOS warn about unsigned apps, and signing costs money. Whether Forever has a macOS client should be checked first.
