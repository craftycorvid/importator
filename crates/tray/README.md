# importer-tray

An icon with a menu that keeps Auctionator's prices up to date. Every hour it downloads new prices and writes them to `Interface/AddOns/Importator_Data`. It needs the Importator and Auctionator addons.

There is no public server yet, so for now it reads the files of an [importer-server](../../deploy/README.md) on the same computer.

## Building

Linux, as one file without dependencies. This needs Clang:

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --release -p importer-tray --target x86_64-unknown-linux-musl
```

Windows, on Windows itself or with [cargo-xwin](https://github.com/rust-cross/cargo-xwin) on Linux:

```sh
cargo xwin build --release -p importer-tray --target x86_64-pc-windows-msvc
```

## Trying it

Serve the published files, and leave this running:

```sh
python3 -m http.server 8642 --bind 127.0.0.1 --directory ~/.local/share/importator/public
```

Then start `importer-tray`:

1. Choose the game's `_forever_` folder.
2. Choose your region and ruleset in the icon's menu.
3. Restart the game once, so that it finds the new addon.

After that, new prices show up at every login or `/reload`.

## Good to know

- It writes two files, `Importator_Data.toc` and `Data.lua`, and never touches the `WTF` folder.
- It refuses to write if `Interface`, `AddOns` or `Importator_Data` is a link to another folder.
- The menu's first line says what is wrong if there is a problem.
- If no update works for ten days, the prices are removed. Blizzard's terms don't allow keeping them longer than 30 days, and the file holds 21.
- The settings are in `~/.config/importator/tray.json`, or `%APPDATA%\importator\tray.json` on Windows. To use another server, set `server` there to its `https://` address while the app is closed.
