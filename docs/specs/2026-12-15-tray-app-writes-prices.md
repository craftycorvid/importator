# Phase 3: the tray app puts published prices into the game

## Problem statement

The server publishes real prices, and the addon can show any prices it is given. Nothing connects the two yet: to see real prices, someone would have to write `Data.lua` by hand every hour.

Players need a small program that does this in the background. It writes into the game's folder, using data from the internet, on computers we don't control. So it must never touch anything but its own two files, and a broken or malicious server must not be able to put anything but prices into the game.

## Approach

`importer-tray` is one Rust program with an icon and a menu, and no window. It downloads the published files for the player's region and rulesets and writes the `Importator_Data` addon.

### The menu

```
Updated 17:50 · prices from 17:32      (status, not clickable)
──────────────
Update now
Game folder…
Region     ▸ ○ EU  ● US
Rulesets   ▸ ☑ PvP  ☐ Normal  ☐ RP  ☐ RP-PvP  ☐ Hardcore
Start with the computer
──────────────
Prices: Blizzard Entertainment         (credit, not clickable)
Quit
```

- **First start:** the folder picker opens by itself. After that, the status line asks for whatever is still missing. Nothing is written until a folder, a region and at least one ruleset are chosen.
- **Problems** never interrupt the player. The status line says what is wrong. The icon changes when the prices are more than 6 hours old, or when the game folder or the data file can't be used.
- **Start with the computer** is off until the player ticks it. It adds an entry to `~/.config/autostart` on Linux, or to the user's own `Run` key on Windows. If the program has moved since, the entry is corrected at the next start.
- **Starting it twice** does nothing: the second copy exits.

Settings are kept in one JSON file in the user's configuration folder. It also holds the server's address, which has no menu entry. Until Phase 5 provides a real one, the built-in address is `http://127.0.0.1:8642/v1/`, served from the Phase 2 folder with one command. Plain HTTP is only accepted for this computer itself; any other address must use HTTPS.

### Updating

It updates at start, then every hour counted from a random minute, so players don't all ask at once. It also updates after "Update now", after a change in the menu, and when the computer wakes up after more than an hour. After a failure it tries again after 5, 10, 20 and 40 minutes, and then hourly.

One update:

1. Download the manifest and pick the houses of the chosen region and rulesets. That is Alliance, Horde and Blackwater for each ruleset. The addon ignores Blackwater until Phase 4.
2. Download the files it doesn't have yet. File names change with their contents, so an unchanged name means unchanged data. Downloaded files are kept in memory only.
3. Check everything (see "Not trusting the server"). If anything fails, stop and leave the existing data file alone.
4. Build `Data.lua` and write it if it changed.

### Writing to the game folder

The chosen folder must be named `_forever_` and contain `Interface/AddOns`. Choosing the folder above it, or one inside it, also works. If Auctionator or Importator isn't installed there, the status line says so.

- The app writes only `Interface/AddOns/Importator_Data/Importator_Data.toc` and `Data.lua`, plus a temporary file in the same folder. It never opens anything under `WTF/`.
- Before each write it resolves the real path. If `Interface`, `AddOns` or `Importator_Data` is a link to somewhere else, it refuses and says so.
- It writes to a new temporary file and renames it. A link in place of `Data.lua` or the temporary file is replaced, not followed.
- If the game is reading the file at that moment and Windows refuses the rename, it tries again every minute. After five minutes this counts as a problem like any other.
- When prices have been written to another game folder, the file in the old one is emptied, because it won't be updated any more.

The `.toc` file needs the game's current interface number, or the game marks the addon as out of date after a patch. The app copies that number from Importator's own `.toc`, and uses 16001 if it can't. The game only finds a new addon folder when it starts, so after creating the folder the status line asks for one restart, until the next hourly update. After that, `/reload` is enough.

### What goes into `Data.lua`

The addon's data format 1, unchanged, with today and the 20 days before it. Auctionator shows 21 days by default. This is less than the server publishes, which keeps the file smaller: at most about 13 MB for one busy ruleset. Items not seen in those 21 days are left out.

**The 30-day limit:** a successful update writes the file again if there is anything new, and always once the UTC day has changed, which drops the oldest day. Without a successful update, the file is left alone until the tenth day after it was written. Then its oldest prices turn 30 days old, and the app replaces it with an empty one. The app reads that date from the file itself, so this also works right after a restart. The addon does nothing when the file is empty.

### Not trusting the server

- The manifest and files are read into the strict types shared with the server. Anything that doesn't fit is refused.
- File names must have exactly the expected form, for the house they belong to. A file's contents must match the hash in its name. Redirects are refused.
- Sizes are limited: 1 MB for the manifest, 30 MB for a house file, and 262,000 different values for a house, which is what the game's Lua can hold in one function. Numbers must be ones the game can represent exactly, and days must be plausible.
- `Data.lua` is built from checked numbers and from names the app knows itself. No text from the server is ever copied into it.

### Systems

Linux gets one fully static program, and Windows one `.exe` without a console window. Both were tried with a throwaway program: on this Linux PC the icon and its menu registered with the desktop without GTK, and the Windows build ran under Wine. The folder picker is the system's own.

### Rejected alternatives

- **A settings window.** It would be clearer on first start, but needs a window toolkit, a larger download and more testing on each system.
- **A command started by a timer,** like the server. It is the simplest to build, but every player would have to set up a timer.
- **Reading the region and characters from the game's own settings.** They are under `WTF/`, which the app must not touch.
- **Keeping downloads on disk.** It would save three or four downloads per start, but adds another place where data has to expire.
- **The server supplying the interface number.** It would let the server put text into a file the game reads. Importator's `.toc` has to be right anyway.
- **Desktop notifications.** They can interrupt a game.

## Scope boundaries

- **No hosting, domain, installer, signing or self-updating.** That is Phase 5. So is a check on a real Windows PC.
- **No macOS version** in this phase.
- **It does not install or update Auctionator or Importator.**
- **No changes to the addon, the data format or the published files.**
- **One game folder and one region at a time.** Several rulesets can be ticked, at the cost of a larger file.
- **No log file and no command line options.** The status line holds the last problem.
- **No automatic reload.** New prices show up at the next login or `/reload`.

## Acceptance criteria

Automated:

1. From a set of published files, `Data.lua` gives the installed Auctionator, through Importator, the right price, age and history for a plain item, a suffixed item and an item not listed today.
2. Each of these is refused and leaves the previous file untouched: cut-off JSON, a wrong hash, another house's file, an unknown format, too large a file, too many values, impossible numbers or days, keys containing Lua code, file names pointing elsewhere, and redirects.
3. Ten thousand randomly damaged inputs are each either refused or produce a `Data.lua` in which every line has the exact expected form.
4. Writing is refused when `Interface`, `AddOns` or `Importator_Data` is a link, when the folder is not `_forever_`, and for anything under `WTF/`. A link in place of `Data.lua` or the temporary file is replaced and its target stays unchanged.
5. After a set-up, several updates and an emptied file, a full listing of the game folder shows that only the two files changed.
6. A write stopped at any point leaves a complete old file or a complete new one.
7. With an adjustable clock: updates follow the times above, unchanged files are not downloaded again, the file never holds more than 21 days, and without updates it is emptied on the tenth day, including right after a restart.
8. An unreachable or failing server leaves the existing prices in place, and the next successful update replaces them. Plain HTTP to another computer is refused.
9. The status line and icon are right for every state: nothing chosen yet, addon missing, updating, up to date, old prices, unusable folder, restart needed.

On this Linux PC:

10. The release build is one statically linked file.
11. **You:** starting without settings and without an `Importator_Data` folder, choosing folder, region and ruleset leads to real prices in Auctionator's tooltips. Three items match the published files.
12. **You:** after a later update, `/reload` shows the new prices.
13. **You:** with the local file server stopped, "Update now" reports the problem and the prices stay. After starting it again, "Update now" works.
14. **You:** with "Start with the computer" ticked, the app is there after logging out and in again. Unticking it removes the entry.

Under Wine:

15. The `.exe` shows its icon, writes the same `Data.lua` as the Linux version apart from the time, and adds and removes its startup entry.

## Open questions

- **Is 6 hours the right limit for "old prices"?** The server's 48-hour test shows how long gaps between snapshots get. The limit can be adjusted then.
- **What do players see on Linux desktops without tray icons, such as plain GNOME?** The app would run with its saved settings but be invisible. Phase 5 has to mention this in the instructions, or find another way in.
- **Does a 13 MB file slow down login or `/reload`?** The Phase 1 test with a 17 MB file showed no problem. Real files reach that size only after three weeks of history.
