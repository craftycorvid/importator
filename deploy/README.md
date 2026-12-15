# Running importer-server

It needs a Linux machine with systemd and an API client from <https://develop.battle.net/access/clients>. It makes outgoing connections only.

## The key

Save the client's ID and secret in `~/.config/importator/blizzard.env`, readable only by you:

```
BLIZZARD_CLIENT_ID=...
BLIZZARD_CLIENT_SECRET=...
```

## Install or update

From the repo folder:

```sh
cargo build --release && install -D target/release/importer-server ~/.local/bin/importer-server
install -Dt ~/.config/systemd/user -m 644 deploy/importer-server.service deploy/importer-server.timer
systemctl --user daemon-reload && systemctl --user enable --now importer-server.timer
```

It runs every 5 minutes while you are logged in. To keep it running after you log out, run `loginctl enable-linger`.

## Check on it

```sh
systemctl --user list-timers importer-server.timer   # last and next run
journalctl --user -u importer-server -n 30           # what it did
```

Each run logs one summary line, and one line for each house with a new snapshot. A run shows as failed if a house could not be checked. Its old prices stay published and the next run tries again.

## Files

Everything is in `~/.local/share/importator/`:

- `public/v1/` is what gets published, starting with `manifest.json`.
- `prices.sqlite` is the database. If you delete it, delete `public` as well: the server only cleans up files that its database knows about.

## Stop or remove it

```sh
systemctl --user disable --now importer-server.timer
rm ~/.config/systemd/user/importer-server.{service,timer} ~/.local/bin/importer-server
rm -r ~/.local/share/importator   # also deletes the collected prices
```

## Unknown bonus IDs

If the log says "unknown bonus IDs", a game patch added new item suffixes. Update the table, then install again:

```sh
python3 -I tools/update_suffixes.py
```
