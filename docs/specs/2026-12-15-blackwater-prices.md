# Blackwater prices stay separate

Phase 4 of [DESIGN.md](../DESIGN.md).

## Problem statement

Blackwater, the neutral auction house, is a market of its own. On US PvP, 41% of the plain items listed both there and at Horde differ in price by more than a factor of two. Auctionator keeps one price per item for the player's ruleset and faction, so:

- at a Blackwater auctioneer, the selling tab suggests faction prices;
- a scan or search at Blackwater overwrites the faction's prices, and that is saved;
- a player can't see what an item costs at Blackwater without going there.

The tray app already writes Blackwater's prices into `Data.lua`. The addon ignores them.

There is also a gap left from Phase 1. Auctionator saves the day of a scan but not the time. After a relog or `/reload`, a snapshot from the same day therefore replaces a newer scan, even if the snapshot is hours older.

## Approach

**One Auctionator database, two price tables.** Importator already gives Auctionator's database a merged table. It now builds a second one for Blackwater and switches between them. The database object stays the same one, so everything that asks it gets the right market's prices. That includes the selling tab, the price history, Auctionator's API, and addons that read the table directly.

A throwaway version of this ran against the installed Auctionator. A Blackwater scan that finished after the window closed reached only the Blackwater table.

### Which market counts

| | Decided by | Why |
|---|---|---|
| Reading prices | The auction house that is open now; the faction's when none is | The design's rule: prices follow the open auction house |
| Recording prices | The auction house opened last; the faction's before the first | Auctionator saves scanned prices in small steps and continues after the window closes |

An auctioneer of the player's own faction means the faction's house. Anything else counts as Blackwater, so an unclear answer from the game can never change faction prices. The switch has to happen before Auctionator's window asks for its first price.

Some addons keep their own copy of Auctionator's prices and refresh it when Auctionator announces new ones. EllesmereUI, VendorSniper, CraftersJournal and ForeverProfiteer do this. Importator sends the same announcement whenever reading moves to the other market, so they don't keep showing the wrong one.

### What is recorded where

| Scanned at | Goes to |
|---|---|
| The faction's house | Auctionator's saved table, as today, and the merged faction table |
| Blackwater | Importator's saved file and the merged Blackwater table |

Auctionator's own code does the recording in all four tables, so rows have its layout and it removes old days as usual. `GetItemCount` keeps counting the saved faction table, also at Blackwater, because PriceHistoryTrends warns when that number drops.

### Importator's saved file

One saved variable, `IMPORTATOR_SAVED`, shared by all characters on the account. Its entries are separated by region, ruleset and house, for example `US PvP Blackwater`:

- **Prices** the player scanned at Blackwater. Both factions share them, because it is the same house.
- **Scan times** for both houses: when each price was last recorded.

It never contains snapshot prices. A scan time is dropped once a newer snapshot is loaded, or after 30 days. After one full scan of both US PvP houses the file holds about 1 MB, calculated from today's lists.

Each entry is stored as packed text, as Auctionator does with its own prices, because the game can't load a saved file with too many different values in it.

If the file isn't in the expected form, Importator starts a new one. A single unreadable entry costs only itself. If the player has turned off Auctionator's price recording, Importator doesn't save anything either and leaves the file as it is, because that setting can belong to one character while the file belongs to all of them.

Auctionator's selling tab can record "no price" for an auction without a buyout or a bid, which removes the item's saved price. At Blackwater, Importator ignores such a record. In the faction's table it changes nothing Auctionator does, and the item gets the snapshot's price.

### Merge rules

Blackwater's table follows the same rules as the faction's: Importator's saved Blackwater prices take the place of Auctionator's saved table. One rule changes for both houses:

- **A scan with a saved time later than the snapshot's always wins.** Otherwise the days decide as before, and the snapshot wins on the same day. A scan without a saved time, or with one in the future, has only its day. The time also beats a later day, because Auctionator sets its date at login and files a scan after midnight under the day before.

### Tooltips

```
Auction (Horde)                      19c
Auction (Blackwater, 3 days ago)     25c
```

- **The same everywhere.** The order and labels don't depend on where the player is. The other lines Auctionator adds (average, age, disenchant value, the total for a letter) always use the faction's prices, so nothing changes meaning at Blackwater.
- **The faction line** replaces Auctionator's "Auction" line. Without a price it says so in Auctionator's words, as today.
- **The Blackwater line** only appears if there is a price. Its age is shown if the price isn't from today.
- Both lines follow Auctionator's existing settings: whether auction prices are shown, and when the price is for the whole stack. Items that can't be auctioned have neither line.
- "Auction" and the faction's name appear in the player's language. "Blackwater" and the age are in English.

Lines that other addons add ask Auctionator themselves, so they follow the open auction house.

### At a Blackwater auctioneer without a Blackwater price

Auctionator behaves as it does for any item it has never seen. It suggests nothing, or applies its vendor price multiplier to gear. The faction's price is not used as a stand-in.

### Without downloaded prices

Phase 1 left Auctionator untouched when there was no usable data. Blackwater scans would then mix into faction prices again whenever the tray app has not run for ten days. So Importator now separates the two markets in any case, and adds snapshot prices for each house that has them.

A data file in an unknown format still causes one chat line, and scans are still kept apart. If a part of Auctionator that Importator needs is missing or has changed, it prints one chat line and changes nothing, as before. Outside the EU and US it does nothing.

### BlackwaterForever

Importator no longer supports running beside this addon. It is little used, and Importator now covers what it does. Its entry in the TOC and its test are removed.

### Rejected alternatives

- **Two separate databases, swapped as a whole.** Tidier, but an addon that keeps a reference to the database would never see Blackwater prices. It also still needs the rule about the auction house opened last.
- **Keep Blackwater scans in Auctionator's saved file under another name.** Saves a file of our own for them, but writes to the file this project promises to leave alone, and the data would remain after Importator is removed.
- **Auctionator's "Auction" line shows the open house, with the other market below.** Less change to the tooltip, but the same label would mean different markets in different places.
- **Suggest the faction price when Blackwater has none.** Always gives a starting point, but the median Blackwater price is 1.5 times Horde's, and nothing would show which market a price came from.

## Scope boundaries

- **No options, windows or slash commands.**
- **No support for BlackwaterForever,** and its saved prices are not imported.
- **No clean-up of old mixing.** Blackwater prices that are already in Auctionator's saved table stay there until a newer faction price replaces them.
- **No Blackwater line in lists or windows,** only in item tooltips.
- **Auctionator's other data is not split.** Its posting history, recent searches and the timer for automatic scans still cover both houses together.
- **No changes to the server, the tray app or either file format.**
- **No prices for the opposite faction's house.**

## Acceptance criteria

**Automated, against the installed Auctionator**

1. With a Blackwater auctioneer open, `Auctionator.API.v1`, the database's price, age, average and history functions, and a direct read of the table all return Blackwater's values. Before opening, after closing, and at a faction auctioneer, they return the faction's.
2. The price Auctionator's selling tab looks up for an item is Blackwater's at Blackwater and the faction's elsewhere. An item without a Blackwater price gives none there.
3. A scan at Blackwater leaves Auctionator's saved table identical. This is tested with the window closed before, during and after the processing of the scan.
4. After that scan and a relog, the scanned Blackwater prices are still there, also for a character of the other faction. A different ruleset or region doesn't see them.
5. A scan at the faction's house changes the saved table exactly as Auctionator alone would, and changes nothing in the Blackwater prices.
6. For each house: after a relog, a scan newer than a same-day snapshot wins and an older one loses. A scan without a saved time, or with one in the future, loses. A scan after midnight wins against a snapshot from shortly before it.
7. `IMPORTATOR_SAVED` never contains a price that came only from a snapshot. Scan times older than the loaded snapshot are removed at login.
8. An addon that refreshes its copy of the prices when Auctionator announces new ones has Blackwater's after a Blackwater auctioneer opens and the faction's after it closes. Opening a faction auctioneer announces nothing.
9. Tooltips have the two lines in the order shown above, identical at a faction auctioneer, at a Blackwater auctioneer and with no window open. Tests cover a missing Blackwater price, a missing faction price, an old Blackwater price, stacks, items that can't be auctioned, and auction prices turned off in Auctionator.
10. The average, age and disenchant lines and the total for a letter show the faction's values at a Blackwater auctioneer.
11. With no data, outdated data or data for the faction only, scans at Blackwater still stay out of the saved table, and nothing is printed.
12. With each part of Auctionator that Importator needs removed in turn, it prints one chat line, and prices, tooltips and saved data are as if Importator were absent.
13. A damaged `IMPORTATOR_SAVED` is replaced without an error, and a single bad entry doesn't cost the others. With price recording turned off in Auctionator, nothing is saved and the file stays as it is. A row without a price in Auctionator's table doesn't stop Importator.
14. All earlier addon tests still pass, apart from the BlackwaterForever test and the rules this spec changes.

**In the game, with BlackwaterForever turned off**

15. At a Blackwater auctioneer, the selling tab suggests the Blackwater price from the tooltip. At a faction auctioneer, it suggests the faction's.
16. Tooltips show both lines in a city, at a faction auctioneer and at a Blackwater auctioneer.
17. After a full scan at Blackwater with the window closed as soon as Auctionator allows, and a logout, the comparison script reports no change in Auctionator's saved prices.
18. After a search at an auctioneer and a `/reload`, the price found by the search is still shown.
19. EllesmereUI, PriceHistoryTrends and VendorSniper work without errors at both houses.

## Open questions

None. A check in the game on 15 December 2026 answered the last one: when the window opens, the game reports "Horde" for a Horde auctioneer and no faction for a Blackwater one. Both events that announce the window were included, so Importator can switch on whichever comes first.
