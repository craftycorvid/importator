# Phase 1: Auctionator uses prices from a hand-made file

Implements Phase 1 of [DESIGN.md](../DESIGN.md).

## Problem statement

Auctionator only knows prices the player has scanned, and it has no supported way to accept prices from elsewhere. Importator depends on being able to supply them without touching the prices Auctionator saves. If that fails, the server and tray app are pointless, so this phase proves it first, using a small data file written by hand.

Other addons matter as much as Auctionator itself. EllesmereUI, ForeverProfiteer, PriceHistoryTrends and VendorSniper all take prices from Auctionator. Most call its functions, but VendorSniper also reads its live price table directly. All of them must see Importator's prices.

This phase also fixes the data file format, which the tray app will have to write in Phase 3.

## Approach

### What gets built

| Path | Purpose |
|---|---|
| `addon/Importator/` | The addon. Requires Auctionator; loads `Importator_Data` first when present |
| `addon/dev/Importator_Data/` | Hand-written sample data in the real format |
| `tests/` | Tests, a generator for full-size sample data, and a script that compares two copies of Auctionator's saved file |

### Attaching to Auctionator

Auctionator creates its price database during `PLAYER_LOGIN`. Importator runs straight after that step, before any other addon can ask for a price:

1. Pick the house that matches the character's region, ruleset and faction.
2. Build a merged table in Auctionator's own layout, from Auctionator's current table and that house's rows.
3. Point `Auctionator.Database.db` at the merged table. The `Auctionator.Database` object itself stays the same one, because BlackwaterForever checks for it.
4. Wrap `SetPrice` so each price Auctionator records goes into the merged table and the saved table.
5. Wrap `GetItemCount` so it still counts the saved table. PriceHistoryTrends warns the player when this number drops sharply, which would otherwise happen whenever Importator is removed.
6. Release `IMPORTATOR_DATA` so unused houses can be freed. The chosen house is kept, because some of Auctionator's slash commands rebuild its database, and Importator then attaches again.

At logout, Importator points `Auctionator.Database.db` back at the saved table. Auctionator does not need this today. It protects the saved file if a later version starts saving from that object.

Steps 1 and 2 finish before anything in Auctionator changes. If something Importator needs is missing or not in the expected form, or the merge fails, it prints one chat line and leaves Auctionator exactly as it was.

If there is simply no usable data, Importator does nothing and prints nothing. That covers a missing `Importator_Data`, no house for this character, the wrong region, and a snapshot more than 30 days old.

### Merge rules

- An item only Auctionator knows keeps its Auctionator data.
- An item only the snapshot knows gets the snapshot's data.
- If both know it, the current price comes from whichever saw it on the later day. On the same day, the snapshot wins.
- Daily history is combined. For each day, the low is the lower of the two, and the high and quantity are the larger.
- Rows built with snapshot data store a low for every day, even when it equals the high. Auctionator's average skips days where the low is missing. Rows only Auctionator knows are left as they are.
- Snapshot days more than 30 days old are left out, and a row with no days left contributes nothing. The file uses UTC days and Auctionator uses local ones, so all of a house's days are shifted together until the snapshot's day is the local day it was taken. If the computer's clock runs behind, the snapshot counts as today.
- Rows found in both sources are copied, never shared, so a merged row cannot reach the saved table.

A price scanned after login goes through `SetPrice`, so it replaces the merged price immediately.

### Data file format, version 1

```lua
IMPORTATOR_DATA = {
  format = 1,
  region = "EU",            -- "EU" or "US"
  written = 1797345498,     -- Unix time
  houses = {
    {
      id = 113,
      ruleset = "PvP",      -- "PvP", "Normal", "Hardcore", "RP" or "RP-PvP"
      faction = "Horde",    -- "Alliance", "Horde" or "Blackwater"
      snapshot = 1797341386, -- Unix time
      items = function() return {
        [2589] = { 98, 2540, "95,110,340;;90,104,512" },
        ["15231:12729"] = { 41000, 2538 },
      } end,
    },
  },
}
```

**Keys** are an item ID, or `"itemID:bonusID"` for gear with a suffix such as "of the Monkey". The plain item ID row of such gear holds the lowest price across all its versions, as Auctionator's does.

**Rows** hold three values:

1. The current price: the lowest price per unit, in copper, in the latest snapshot that listed the item. This can be higher than that day's low.
2. The day of that snapshot, as the number of whole days since 1 January 2020 UTC.
3. Optionally, daily history as text, starting on the last seen day and going back one day per entry. Each entry is `low,high,quantity`. An empty entry is a day the item was not seen. Without this field, the row counts as one day whose low and high are both the price.

**`items` is a function** so that each house has its own limit on distinct values (about 262,000 in standard Lua 5.1), and so that houses the character does not use are never built.

**Suffixes:** Auctionator identifies a suffix by its own number, not by bonus ID, and some names ("of Intellect", "of Spirit", "of Stamina") have two numbers. Importator looks the numbers up in Auctionator's tables at login. It stores the row under every number with the same name. If several rows apply, the one from the later day is used, and the lower price within the same day. Unknown bonus IDs are skipped.

### Tests

Tests run outside the game under LuaJIT, against the installed copy of Auctionator, with small stand-ins for the game's own functions. The Auctionator path is an argument. Without a valid path the run fails with a clear message rather than passing quietly. No Auctionator code is copied into this repo.

### In-game setup

The addon is linked into the game folder, so edits are picked up without copying. The commands are run by hand:

```sh
ADDONS="<WoW folder>/_forever_/Interface/AddOns"
ln -s "$PWD/addon/Importator" "$ADDONS/Importator"
ln -s "$PWD/addon/dev/Importator_Data" "$ADDONS/Importator_Data"
```

The second link must be removed before Phase 3, because the tray app will refuse to write through it.

### Rejected alternatives

- **Intercept each price lookup and leave Auctionator's table alone.** It used about 7 MB per house instead of 32 MB. But addons that read the live table directly would miss our prices, and we would have to rewrite Auctionator's age, average and history code.
- **Use Auctionator's layout in the data file itself.** This removes the merge code for new items. But it ties the tray app to Auctionator's private layout, so an Auctionator update could break both programs.
- **Make Auctionator's saved table answer for items it lacks.** Direct readers would see new items, but not better data for items already scanned. It also puts our code inside the table we promise not to touch.
- **Test against our own imitation of Auctionator.** It would run in CI, but would keep passing after an Auctionator update broke the addon.

## Scope boundaries

- **No Blackwater support.** The addon ignores Blackwater houses, shows no second tooltip line and does not divert Blackwater scans. That is Phase 4. Without BlackwaterForever, Blackwater scans still mix into faction prices, as they do today.
- **No real prices.** The server and tray app are later phases.
- **No saved data of its own, and no options or slash commands.**
- **No label showing that a price came from a snapshot.** It looks like any other Auctionator price.
- **No daily history for suffixed gear** in the sample or full-size data. The format allows it; DESIGN.md lists its cost as an open question.
- **No automated tests in CI.** They need an installed Auctionator.

**Known limit:** Auctionator saves the day of a scan, not the time. After a scan and then a `/reload` or relog, a snapshot from the same day wins even if it is slightly older than the scan. The scan is still saved. Fixing this needs a saved file of our own, which Phase 4 adds.

## Acceptance criteria

**Automated, against the installed Auctionator**

1. For an item only in the snapshot, the price and age are correct through every price and age function in `Auctionator.API.v1`, by item ID and by item link. The "exact price" functions return true.
2. `GetPrice`, `GetFirstPrice`, `GetPriceAge`, `GetMeanPrice` and `GetPriceHistory` return values that match the merge rules. The average includes days with a single price.
3. Reading `Auctionator.Database.db` directly shows the merged rows, including daily highs.
4. Suffixed gear resolves to its own row, including for the three names that have two numbers.
5. Each merge rule has a test, including an older and a newer scan, the same day, and time zones on both sides of UTC.
6. After the merge, the saved price table is identical to before.
7. Prices survive Auctionator rebuilding its database. A price recorded after login is returned immediately. The saved table then gains exactly what Auctionator alone would have saved, and no snapshot data.
8. `GetItemCount` matches the saved table.
9. With the installed BlackwaterForever loaded, a price recorded at a Blackwater auctioneer changes neither the faction price nor the saved table. If that addon is not installed, the test is reported as skipped.
10. With each Auctionator function or table that Importator needs removed in turn, it prints one chat line and Auctionator behaves as if Importator were absent. An unsupported `format` does the same.
11. With no usable data, nothing is printed and nothing changes. This is tested for missing data, the wrong region, no matching house and a snapshot over 30 days old.

**In the game**

12. An item never scanned shows the hand-written price in Auctionator's tooltip.
13. EllesmereUI, PriceHistoryTrends and VendorSniper each show or use that price without errors.
14. Searching for that item at the auction house replaces the price immediately.
15. After a session that never opens the auction house, the comparison script reports no change in Auctionator's saved prices.
16. A generated file with six full-size houses (two rulesets) loads without errors, and prices from it show in tooltips.
17. DESIGN.md records whether `/reload` picks up a changed `Data.lua` or a restart is needed.

## Open questions

- **Do the region and ruleset checks work as expected in the Forever client?** Auctionator relies on the same ruleset flags, but nothing we have read confirms the region number. Criterion 12 covers both for one character only. The other rulesets are tested outside the game.
- **How noticeable is the merge at login?** The prototype took 64 ms for one full-size house outside the game. Criterion 16 is the first measurement in the client. If it causes a visible hitch, the merge can be split into steps, at the cost of a brief moment without prices.
