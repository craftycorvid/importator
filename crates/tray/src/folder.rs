// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's folder. This is the only module that writes there, and it only ever writes two files,
//! both in `Interface/AddOns/Importator_Data`.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const GAME: &str = "_forever_";
const ADDON: &str = "Importator_Data";
const DATA: &str = "Data.lua";
const TOC: &str = "Importator_Data.toc";

/// The game version of the `.toc` file if Importator's own can't be read.
const INTERFACE: &str = "16001";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The chosen folder isn't there, for example because its disk is missing.
    Gone,
    /// There is no `_forever_` folder with `Interface/AddOns` in it.
    NotTheGame,
    /// This folder is a link to somewhere else.
    Link(&'static str),
    /// Another program is using the file at the moment.
    Busy,
    /// Writing failed for another reason.
    Write(io::ErrorKind),
}

/// Called between steps. Tests stop the writing there; in normal use it does nothing.
type Checkpoint<'a> = &'a mut dyn FnMut() -> io::Result<()>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameFolder {
    /// The real path of the `_forever_` folder.
    root: PathBuf,
}

impl GameFolder {
    /// Accepts the `_forever_` folder, the one above it, or any folder inside it.
    pub fn find(chosen: &Path) -> Result<Self, Problem> {
        let named = chosen.ancestors().find(|folder| folder.file_name().is_some_and(|name| name == GAME));
        let root = match fs::canonicalize(named.map_or_else(|| chosen.join(GAME), Path::to_path_buf)) {
            Ok(root) => root,
            Err(_) if chosen.exists() => return Err(Problem::NotTheGame),
            Err(_) => return Err(Problem::Gone),
        };
        let in_wtf = root.components().any(|part| part.as_os_str().eq_ignore_ascii_case("WTF"));
        if root.file_name().is_none_or(|name| name != GAME) || in_wtf || !root.join("Interface/AddOns").is_dir() {
            return Err(Problem::NotTheGame);
        }
        Ok(GameFolder { root })
    }

    /// The first addon that the prices need and that isn't installed.
    pub fn missing_addon(&self) -> Option<&'static str> {
        let addons = self.root.join("Interface/AddOns");
        ["Auctionator", "Importator"].into_iter().find(|name| !addons.join(name).is_dir())
    }

    /// Whether the files could be written. `install` checks this again.
    pub fn check(&self) -> Result<(), Problem> {
        self.addon_folder().map(|_| ())
    }

    /// The current `Data.lua`, if there is one.
    pub fn data(&self) -> Option<String> {
        read_own(&self.addon_folder().ok()?.join(DATA))
    }

    /// Writes `Data.lua`, and the `.toc` file if it isn't there or out of date. Returns whether the
    /// addon is new, because the game only finds new addons when it starts.
    pub fn install(&self, data: &str) -> Result<bool, Problem> {
        let result = self.install_stepwise(data, &mut || Ok(()));
        if result.is_err()
            && let Ok(folder) = self.addon_folder()
        {
            for name in [DATA, TOC] {
                let _ = fs::remove_file(temporary(&folder.join(name)));
            }
        }
        result
    }

    fn install_stepwise(&self, data: &str, checkpoint: Checkpoint) -> Result<bool, Problem> {
        let folder = self.addon_folder()?;
        if !folder.exists() {
            fs::create_dir(&folder)?;
            checkpoint()?;
        }
        // The data comes first: without the .toc file, the game ignores the folder.
        replace(&folder.join(DATA), data, checkpoint)?;
        checkpoint()?;
        let (old, new) = (read_own(&folder.join(TOC)), self.toc());
        if old.as_ref() != Some(&new) {
            replace(&folder.join(TOC), &new, checkpoint)?;
        }
        Ok(old.is_none())
    }

    /// The folder to write to. It may not exist yet, but if it does, it is really there and not
    /// somewhere else.
    fn addon_folder(&self) -> Result<PathBuf, Problem> {
        let mut path = self.root.clone();
        for name in ["Interface", "AddOns", ADDON] {
            path.push(name);
            let info = match fs::symlink_metadata(&path) {
                Ok(info) => info,
                Err(e) if e.kind() == io::ErrorKind::NotFound && name == ADDON => break,
                Err(_) if !self.root.exists() => return Err(Problem::Gone),
                Err(_) => return Err(Problem::NotTheGame),
            };
            if info.is_symlink() || !fs::canonicalize(&path)?.as_os_str().eq_ignore_ascii_case(&path) {
                return Err(Problem::Link(name));
            }
            if !info.is_dir() {
                return Err(Problem::NotTheGame);
            }
        }
        Ok(path)
    }

    fn toc(&self) -> String {
        let importator = self.root.join("Interface/AddOns/Importator/Importator.toc");
        let own = fs::read_to_string(importator).ok();
        let interface = own.as_deref().and_then(interface).unwrap_or(INTERFACE);
        format!(
            "## Interface: {interface}\n\
             ## Title: Importator Data\n\
             ## Notes: Prices from Blizzard's auction house data. Written by importer-tray.\n\
             ## Author: craftycorvid\n\
             ## Version: 1\n\n{DATA}\n"
        )
    }
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Problem::Write(error.kind())
    }
}

/// The interface numbers in a `.toc` file, if they are nothing but numbers.
fn interface(toc: &str) -> Option<&str> {
    let field =
        |line| str::strip_prefix(line, "##")?.trim_start().strip_prefix("Interface")?.trim_start().strip_prefix(':');
    let numbers = toc.lines().find_map(field)?.trim();
    let is_number = |text: &str| (1..=7).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    numbers.split(',').all(|part| is_number(part.trim())).then_some(numbers)
}

/// Reads a file, but not through a link.
fn read_own(path: &Path) -> Option<String> {
    fs::symlink_metadata(path).ok()?.is_file().then(|| fs::read_to_string(path).ok())?
}

fn temporary(path: &Path) -> PathBuf {
    path.with_added_extension("tmp")
}

/// Puts a complete file at `path`, or leaves whatever was there. Links are replaced, not followed.
fn replace(path: &Path, text: &str, checkpoint: Checkpoint) -> Result<(), Problem> {
    let temporary = temporary(path);
    match fs::remove_file(&temporary) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    let mut file = File::create_new(&temporary)?;
    let (first, rest) = text.as_bytes().split_at(text.len() / 2);
    file.write_all(first)?;
    checkpoint()?;
    file.write_all(rest)?;
    file.sync_all()?;
    drop(file);
    checkpoint()?;
    fs::rename(&temporary, path).map_err(|e| if is_in_use(&e) { Problem::Busy } else { e.into() })
}

/// Windows doesn't replace a file while another program reads it. Depending on how it was opened, the
/// error is "access denied", "sharing violation" or "lock violation".
fn is_in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;

    /// A made-up game installation.
    pub struct Game {
        pub disk: tempfile::TempDir,
    }

    impl Game {
        pub fn installed() -> Self {
            let game = Game { disk: tempfile::tempdir().unwrap() };
            for (path, text) in [
                ("_forever_/Wow.exe", "game"),
                ("_forever_/WTF/Config.wtf", "SET portal \"US\""),
                ("_forever_/WTF/Account/1/SavedVariables/Auctionator.lua", "AUCTIONATOR_PRICE_DATABASE = {}"),
                ("_forever_/Interface/AddOns/Auctionator/Auctionator.toc", "## Interface: 16001\n"),
                ("_forever_/Interface/AddOns/Importator/Importator.toc", "## Interface: 16002\n## Title: Importator\n"),
                ("_retail_/Interface/AddOns/Other/Other.toc", "## Interface: 120000\n"),
            ] {
                game.write(path, text);
            }
            game
        }
        pub fn path(&self, path: &str) -> PathBuf {
            self.disk.path().join("World of Warcraft").join(path)
        }
        pub fn write(&self, path: &str, text: &str) {
            let path = self.path(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        pub fn find(&self) -> GameFolder {
            GameFolder::find(&self.path("_forever_")).unwrap()
        }
        /// Every file, folder and link below the disk, with its contents and time of change.
        pub fn listing(&self) -> BTreeMap<String, String> {
            fn walk(folder: &Path, root: &Path, found: &mut BTreeMap<String, String>) {
                for entry in fs::read_dir(folder).unwrap() {
                    let path = entry.unwrap().path();
                    let info = fs::symlink_metadata(&path).unwrap();
                    let name = path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
                    let what = if info.is_symlink() {
                        format!("link to {:?}", fs::read_link(&path).unwrap())
                    } else if info.is_dir() {
                        walk(&path, root, found);
                        "folder".into()
                    } else {
                        format!("{:?} {}", info.modified().unwrap(), fs::read_to_string(&path).unwrap())
                    };
                    found.insert(name, what);
                }
            }
            let mut found = BTreeMap::new();
            walk(self.disk.path(), self.disk.path(), &mut found);
            found
        }
        pub fn data(&self) -> Option<String> {
            fs::read_to_string(self.path("_forever_/Interface/AddOns/Importator_Data/Data.lua")).ok()
        }
        pub fn toc(&self) -> Option<String> {
            fs::read_to_string(self.path("_forever_/Interface/AddOns/Importator_Data/Importator_Data.toc")).ok()
        }
    }

    /// The entries that differ between two listings.
    pub fn changes(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
        let mut names: Vec<_> = before.keys().chain(after.keys()).filter(|n| before.get(*n) != after.get(*n)).collect();
        names.sort();
        names.dedup();
        names.into_iter().map(|name| name.rsplit("AddOns/").next().unwrap().to_string()).collect()
    }

    #[test]
    fn the_game_is_found_from_folders_around_it() {
        let game = Game::installed();
        let expected = game.find();
        for chosen in
            ["", "_forever_", "_forever_/Interface", "_forever_/Interface/AddOns/Auctionator", "_forever_/WTF"]
        {
            assert_eq!(GameFolder::find(&game.path(chosen)).as_ref(), Ok(&expected), "from {chosen:?}");
        }
        assert_eq!(expected.root, fs::canonicalize(game.path("_forever_")).unwrap());
    }

    #[test]
    fn other_folders_are_refused() {
        let game = Game::installed();
        assert_eq!(GameFolder::find(&game.path("_retail_")), Err(Problem::NotTheGame));
        assert_eq!(GameFolder::find(game.disk.path()), Err(Problem::NotTheGame));
        assert_eq!(GameFolder::find(&game.path("_ptr_")), Err(Problem::Gone));
        assert_eq!(GameFolder::find(&game.path("_forever_/Interface/Missing")).map(|_| ()), Ok(()));
        // A folder with the right name, but without the game's folders in it.
        fs::create_dir_all(game.disk.path().join("empty/_forever_")).unwrap();
        assert_eq!(GameFolder::find(&game.disk.path().join("empty/_forever_")), Err(Problem::NotTheGame));
    }

    #[test]
    fn nothing_below_a_wtf_folder_counts_as_the_game() {
        let game = Game::installed();
        for wtf in ["_forever_/WTF", "_forever_/wtf/Account"] {
            game.write(&format!("{wtf}/_forever_/Interface/AddOns/x/x.toc"), "");
            let chosen = game.path(&format!("{wtf}/_forever_"));
            assert_eq!(GameFolder::find(&chosen), Err(Problem::NotTheGame), "{wtf}");
        }
    }

    #[test]
    fn only_the_two_files_change() {
        let game = Game::installed();
        let before = game.listing();
        assert_eq!(game.find().install("first"), Ok(true));
        let first = game.listing();
        assert_eq!(
            changes(&before, &first),
            ["Importator_Data", "Importator_Data/Data.lua", "Importator_Data/Importator_Data.toc"]
        );
        assert_eq!(game.data().unwrap(), "first");
        assert_eq!(game.find().install("second, which is longer"), Ok(false));
        assert_eq!(changes(&first, &game.listing()), ["Importator_Data/Data.lua"]);
        assert_eq!(game.data().unwrap(), "second, which is longer");
        assert_eq!(game.find().data().unwrap(), "second, which is longer");
    }

    #[test]
    fn the_addon_has_the_interface_number_of_importator() {
        let interface = |toc: Option<&str>| {
            let game = Game::installed();
            let path = "_forever_/Interface/AddOns/Importator/Importator.toc";
            match toc {
                Some(text) => game.write(path, text),
                None => fs::remove_file(game.path(path)).unwrap(),
            }
            game.find().install("").unwrap();
            let toc = game.toc().unwrap();
            assert!(toc.ends_with("\n\nData.lua\n"), "{toc}");
            toc.lines().next().unwrap().to_string()
        };
        assert_eq!(interface(Some("## Title: x\r\n## Interface: 16002\r\n")), "## Interface: 16002");
        assert_eq!(interface(Some("## Interface: 16002, 16003\n")), "## Interface: 16002, 16003");
        assert_eq!(interface(Some("##Interface:16002\n")), "## Interface: 16002");
        for unusable in [
            None,
            Some(""),
            Some("## Interface:\n"),
            Some("## Interface: x\n"),
            Some("## Interface: 16002 Evil.lua\n"),
            Some("## Interface: 1234567890123\n"),
            Some("## Interface: 16002,\n"),
            Some("# Interface: 16002\n"),
        ] {
            assert_eq!(interface(unusable), "## Interface: 16001", "{unusable:?}");
        }
    }

    #[test]
    fn a_new_interface_number_is_taken_over() {
        let game = Game::installed();
        game.find().install("").unwrap();
        game.write("_forever_/Interface/AddOns/Importator/Importator.toc", "## Interface: 17000\n");
        assert_eq!(game.find().install(""), Ok(false), "the game already knows the addon");
        assert!(game.toc().unwrap().starts_with("## Interface: 17000\n"));
    }

    #[test]
    fn missing_addons_are_named() {
        let game = Game::installed();
        assert_eq!(game.find().missing_addon(), None);
        fs::remove_dir_all(game.path("_forever_/Interface/AddOns/Importator")).unwrap();
        assert_eq!(game.find().missing_addon(), Some("Importator"));
        fs::remove_dir_all(game.path("_forever_/Interface/AddOns/Auctionator")).unwrap();
        assert_eq!(game.find().missing_addon(), Some("Auctionator"));
    }

    #[test]
    fn a_stopped_write_leaves_a_complete_file() {
        let (old, new) = ("old ".repeat(1000), "newer ".repeat(1000));
        for installed_before in [true, false] {
            let mut stops = 0;
            loop {
                let game = Game::installed();
                if installed_before {
                    game.find().install(&old).unwrap();
                }
                let mut left = stops;
                let result = game.find().install_stepwise(&new, &mut || {
                    if left == 0 {
                        return Err(io::Error::other("stopped"));
                    }
                    left -= 1;
                    Ok(())
                });
                match game.data() {
                    Some(data) => {
                        assert!(data == new || installed_before && data == old, "stopped after {stops} steps")
                    }
                    None => assert!(!installed_before, "stopped after {stops} steps"),
                }
                // The game must never see the addon without its data.
                assert!(game.toc().is_none() || game.data().is_some(), "stopped after {stops} steps");
                if result.is_ok() {
                    break;
                }
                assert_eq!(game.find().install(&new).map(|_| ()), Ok(()), "stopped after {stops} steps");
                assert_eq!((game.data(), game.toc().is_some()), (Some(new.clone()), true));
                let folder = fs::read_dir(game.path("_forever_/Interface/AddOns/Importator_Data")).unwrap();
                assert_eq!(folder.count(), 2, "stopped after {stops} steps");
                stops += 1;
            }
            assert!(stops >= 3, "only {stops} places to stop");
        }
    }

    #[test]
    fn a_folder_that_goes_away_is_noticed() {
        let game = Game::installed();
        let folder = game.find();
        fs::remove_dir_all(game.path("_forever_/Interface")).unwrap();
        assert_eq!(folder.install("x"), Err(Problem::NotTheGame));
        assert!(!game.path("_forever_/Interface").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_file_the_game_is_reading_is_left_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let game = Game::installed();
        let folder = game.find();
        folder.install("old").unwrap();
        let path = game.path("_forever_/Interface/AddOns/Importator_Data/Data.lua");
        const SHARE_READ: u32 = 1;
        let reading = File::options().read(true).share_mode(SHARE_READ).open(path).unwrap();
        assert_eq!(folder.install("new"), Err(Problem::Busy));
        assert_eq!(game.data().unwrap(), "old");
        drop(reading);
        assert_eq!(folder.install("new"), Ok(false));
        assert_eq!(game.data().unwrap(), "new");
    }

    #[cfg(windows)]
    #[test]
    fn linked_folders_are_refused_on_windows() {
        let game = Game::installed();
        let target = game.disk.path().join("elsewhere");
        fs::create_dir(&target).unwrap();
        let link = game.path("_forever_/Interface/AddOns/Importator_Data");
        std::os::windows::fs::symlink_dir(&target, &link).unwrap();
        assert_eq!(game.find().install("new"), Err(Problem::Link("Importator_Data")));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    }

    #[cfg(unix)]
    mod links {
        use super::*;
        use std::os::unix::fs::symlink;

        /// Moves a folder somewhere else and leaves a link to it.
        fn link(game: &Game, path: &str) -> PathBuf {
            let target = game.disk.path().join("elsewhere");
            fs::rename(game.path(path), &target).unwrap();
            symlink(&target, game.path(path)).unwrap();
            target
        }

        #[test]
        fn linked_folders_are_refused() {
            for (path, name) in [
                ("_forever_/Interface", "Interface"),
                ("_forever_/Interface/AddOns", "AddOns"),
                ("_forever_/Interface/AddOns/Importator_Data", "Importator_Data"),
            ] {
                let game = Game::installed();
                let folder = game.find();
                folder.install("old").unwrap();
                link(&game, path);
                let before = game.listing();
                assert_eq!(folder.install("new"), Err(Problem::Link(name)));
                assert_eq!(folder.data(), None, "read through a link");
                assert_eq!(
                    GameFolder::find(&game.path("_forever_")).and_then(|f| f.install("new")),
                    Err(Problem::Link(name))
                );
                assert_eq!(changes(&before, &game.listing()), [""; 0]);
            }
        }

        #[test]
        fn a_link_to_nowhere_is_refused() {
            let game = Game::installed();
            let target = game.disk.path().join("nowhere");
            symlink(&target, game.path("_forever_/Interface/AddOns/Importator_Data")).unwrap();
            assert_eq!(game.find().install("new"), Err(Problem::Link("Importator_Data")));
            assert!(!target.exists());
        }

        #[test]
        fn a_link_into_wtf_is_refused() {
            let game = Game::installed();
            symlink(game.path("_forever_/WTF"), game.path("_forever_/Interface/AddOns/Importator_Data")).unwrap();
            let before = game.listing();
            assert_eq!(game.find().install("new"), Err(Problem::Link("Importator_Data")));
            assert_eq!(changes(&before, &game.listing()), [""; 0]);
        }

        #[test]
        fn linked_files_are_replaced_and_their_targets_stay() {
            let saved = "_forever_/WTF/Account/1/SavedVariables/Auctionator.lua";
            for name in ["Data.lua", "Data.lua.tmp", "Importator_Data.toc", "Importator_Data.toc.tmp"] {
                let game = Game::installed();
                let folder = game.find();
                let link = game.path("_forever_/Interface/AddOns/Importator_Data").join(name);
                fs::create_dir_all(link.parent().unwrap()).unwrap();
                symlink(game.path(saved), &link).unwrap();
                let before = game.listing();
                assert_eq!(folder.data(), None, "read through {name}");
                folder.install("new").unwrap();
                let changed = changes(&before, &game.listing());
                assert!(changed.iter().all(|path| path.starts_with("Importator_Data/")), "{name}: {changed:?}");
                assert_eq!(game.data().unwrap(), "new");
                assert!(!fs::symlink_metadata(&link).is_ok_and(|info| info.is_symlink()), "{name} is still a link");
            }
        }

        #[test]
        fn a_second_name_for_the_same_file_keeps_its_contents() {
            let game = Game::installed();
            let saved = game.path("_forever_/WTF/Account/1/SavedVariables/Auctionator.lua");
            let data = game.path("_forever_/Interface/AddOns/Importator_Data/Data.lua");
            fs::create_dir_all(data.parent().unwrap()).unwrap();
            fs::hard_link(&saved, &data).unwrap();
            fs::hard_link(&saved, data.with_extension("lua.tmp")).unwrap();
            game.find().install("new").unwrap();
            assert_eq!(fs::read_to_string(saved).unwrap(), "AUCTIONATOR_PRICE_DATABASE = {}");
        }

        #[test]
        fn links_on_the_way_to_the_game_are_fine() {
            let game = Game::installed();
            let shortcut = game.disk.path().join("shortcut");
            symlink(game.path(""), &shortcut).unwrap();
            assert_eq!(GameFolder::find(&shortcut), Ok(game.find()));
            assert_eq!(GameFolder::find(&shortcut.join("_forever_")), Ok(game.find()));
            // But not a link that only has the right name.
            fs::create_dir_all(game.disk.path().join("trap/Interface/AddOns")).unwrap();
            fs::create_dir_all(game.disk.path().join("other")).unwrap();
            let named = game.disk.path().join("other/_forever_");
            symlink(game.disk.path().join("trap"), &named).unwrap();
            assert_eq!(GameFolder::find(&named), Err(Problem::NotTheGame));
        }
    }
}
