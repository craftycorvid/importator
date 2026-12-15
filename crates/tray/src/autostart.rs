// SPDX-License-Identifier: GPL-3.0-or-later
//! The entry that starts the program with the computer. The system's own record of it is the only
//! one, so the menu always shows what is really set up.

use std::io;
use std::path::{Path, PathBuf};

pub struct Autostart {
    entry: system::Entry,
    program: PathBuf,
}

impl Autostart {
    /// `configuration` is the player's configuration folder, and only used on Linux.
    pub fn new(configuration: &Path, program: PathBuf) -> Self {
        Autostart { entry: system::Entry::new(configuration), program }
    }

    pub fn is_on(&self) -> bool {
        self.entry.read().is_some()
    }

    pub fn set(&self, on: bool) -> io::Result<()> {
        if on { self.entry.write(&self.command()?) } else { self.entry.remove() }
    }

    /// Corrects an entry that points to where the program used to be.
    pub fn correct(&self) -> io::Result<()> {
        match self.entry.read() {
            Some(old) if old != self.command()? => self.set(true),
            _ => Ok(()),
        }
    }

    fn command(&self) -> io::Result<String> {
        let path = self.program.to_str().filter(|path| !path.contains(char::is_control));
        path.map(system::command).ok_or_else(|| io::ErrorKind::InvalidFilename.into())
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::{Path, PathBuf};
    use std::{fs, io};

    /// The path of a desktop entry.
    pub struct Entry(pub PathBuf);

    impl Entry {
        pub fn new(configuration: &Path) -> Self {
            Entry(configuration.join("autostart/importer-tray.desktop"))
        }

        /// The command. `None` if there is no entry, or if other software has switched it off.
        pub fn read(&self) -> Option<String> {
            let text = fs::read_to_string(&self.0).ok()?;
            let field = |name| {
                let fields = text.lines().filter_map(|line| line.split_once('='));
                fields
                    .map(|(key, value)| (key.trim(), value.trim()))
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value)
            };
            let off = field("Hidden") == Some("true") || field("X-GNOME-Autostart-enabled") == Some("false");
            if off { None } else { Some(field("Exec").unwrap_or_default().into()) }
        }

        pub fn write(&self, command: &str) -> io::Result<()> {
            let text = format!(
                "[Desktop Entry]\nType=Application\nName=Importator\n\
                 Comment=Keeps Auctionator's prices up to date\nExec={command}\nTerminal=false\n"
            );
            fs::create_dir_all(self.0.parent().expect("the entry is in a folder"))?;
            fs::write(&self.0, text)
        }

        pub fn remove(&self) -> io::Result<()> {
            match fs::remove_file(&self.0) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }

    pub fn command(program: &str) -> String {
        // Once for the quotes around the path, and once more because it is in a desktop file.
        let mut path = String::new();
        for c in program.chars() {
            match c {
                '"' | '`' | '$' => path.push_str(r"\\"),
                '\\' => path.push_str(r"\\\"),
                '%' => path.push('%'),
                _ => {}
            }
            path.push(c);
        }
        format!("\"{path}\"")
    }
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::path::Path;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    const NAME: &str = "importer-tray";

    /// Two keys of the player's own part of the registry.
    pub struct Entry {
        /// What Windows starts.
        pub run: String,
        /// Where the task manager notes what it has switched off.
        pub approved: String,
    }

    impl Entry {
        pub fn new(_configuration: &Path) -> Self {
            let windows = r"Software\Microsoft\Windows\CurrentVersion";
            Entry { run: format!(r"{windows}\Run"), approved: format!(r"{windows}\Explorer\StartupApproved\Run") }
        }

        /// The command. `None` if there is no entry, or if the task manager has switched it off.
        pub fn read(&self) -> Option<String> {
            let player = RegKey::predef(HKEY_CURRENT_USER);
            let command = player.open_subkey(&self.run).ok()?.get_value(NAME).ok()?;
            let approved = player.open_subkey(&self.approved).and_then(|key| key.get_raw_value(NAME));
            // An odd first byte means that it is switched off.
            let off = approved.is_ok_and(|value| value.bytes.first().is_some_and(|byte| byte % 2 == 1));
            if off { None } else { Some(command) }
        }

        pub fn write(&self, command: &str) -> io::Result<()> {
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&self.run)?;
            key.set_value(NAME, &command)?;
            delete(&self.approved)
        }

        pub fn remove(&self) -> io::Result<()> {
            delete(&self.run)?;
            delete(&self.approved)
        }
    }

    fn delete(key: &str) -> io::Result<()> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(key, KEY_SET_VALUE);
        match key.and_then(|key| key.delete_value(NAME)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn command(program: &str) -> String {
        format!("\"{program}\"") // a Windows path can't contain quotes
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use std::fs;

    fn read(configuration: &tempfile::TempDir) -> Option<String> {
        fs::read_to_string(configuration.path().join("autostart/importer-tray.desktop")).ok()
    }

    fn autostart(configuration: &tempfile::TempDir, program: &str) -> Autostart {
        Autostart::new(configuration.path(), program.into())
    }

    #[test]
    fn the_entry_is_added_and_removed() {
        let configuration = tempfile::tempdir().unwrap();
        let autostart = autostart(&configuration, "/opt/importer-tray");
        assert!(!autostart.is_on());
        autostart.set(false).unwrap();
        autostart.set(true).unwrap();
        assert!(autostart.is_on());
        let text = read(&configuration).unwrap();
        assert!(text.starts_with("[Desktop Entry]\nType=Application\nName=Importator\n"), "{text}");
        assert!(text.contains("\nExec=\"/opt/importer-tray\"\n"), "{text}");
        autostart.set(false).unwrap();
        assert!(!autostart.is_on());
        assert_eq!(read(&configuration), None);
    }

    #[test]
    fn a_moved_program_corrects_its_entry() {
        let configuration = tempfile::tempdir().unwrap();
        let moved = autostart(&configuration, "/new place/importer-tray");
        moved.correct().unwrap();
        assert_eq!(read(&configuration), None, "only an existing entry is corrected");
        autostart(&configuration, "/old/importer-tray").set(true).unwrap();
        moved.correct().unwrap();
        assert!(read(&configuration).unwrap().contains("\nExec=\"/new place/importer-tray\"\n"));
    }

    #[test]
    fn an_entry_that_is_switched_off_elsewhere_stays_off() {
        for off in ["Hidden=true\n", "X-GNOME-Autostart-enabled=false\n", "X-GNOME-Autostart-enabled = false\n"] {
            let configuration = tempfile::tempdir().unwrap();
            autostart(&configuration, "/old/importer-tray").set(true).unwrap();
            let text = read(&configuration).unwrap() + off;
            fs::write(configuration.path().join("autostart/importer-tray.desktop"), &text).unwrap();
            let moved = autostart(&configuration, "/new/importer-tray");
            assert!(!moved.is_on(), "{off}");
            moved.correct().unwrap();
            assert_eq!(read(&configuration).unwrap(), text);
            moved.set(true).unwrap();
            assert!(moved.is_on(), "{off}");
        }
    }

    #[test]
    fn other_changes_to_the_entry_stay() {
        let configuration = tempfile::tempdir().unwrap();
        let autostart = autostart(&configuration, "/opt/importer-tray");
        autostart.set(true).unwrap();
        let text = read(&configuration).unwrap() + "X-GNOME-Autostart-enabled=true\nX-GNOME-Autostart-Delay=20\n";
        fs::write(configuration.path().join("autostart/importer-tray.desktop"), &text).unwrap();
        autostart.correct().unwrap();
        assert!(autostart.is_on());
        assert_eq!(read(&configuration).unwrap(), text);
    }

    #[test]
    fn special_characters_in_the_path_are_escaped() {
        for (program, expected) in [
            ("/a b/c", r#"Exec="/a b/c""#),
            ("/50%/c", r#"Exec="/50%%/c""#),
            ("/a$b/c", r#"Exec="/a\\$b/c""#),
            ("/a`b/c", r#"Exec="/a\\`b/c""#),
            (r#"/a"b/c"#, r#"Exec="/a\\"b/c""#),
            (r"/a\b/c", r#"Exec="/a\\\\b/c""#),
        ] {
            let configuration = tempfile::tempdir().unwrap();
            autostart(&configuration, program).set(true).unwrap();
            let text = read(&configuration).unwrap();
            assert!(text.lines().any(|line| line == expected), "{program}: {text}");
        }
        // A line break can't be written, and would allow adding other lines.
        let configuration = tempfile::tempdir().unwrap();
        assert!(autostart(&configuration, "/a\nHidden=true/c").set(true).is_err());
        assert_eq!(read(&configuration), None);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use winreg::enums::{HKEY_CURRENT_USER, REG_BINARY};
    use winreg::{RegKey, RegValue};

    #[test]
    fn the_entry_is_added_corrected_and_removed() {
        let entry = || system::Entry {
            run: r"Software\importer-tray-test\Run".into(),
            approved: r"Software\importer-tray-test\Approved".into(),
        };
        let autostart = |program: &str| Autostart { entry: entry(), program: program.into() };
        autostart(r"C:\x.exe").set(false).unwrap();
        assert!(!autostart(r"C:\x.exe").is_on());
        autostart(r"C:\x.exe").correct().unwrap();
        assert!(!autostart(r"C:\x.exe").is_on(), "only an existing entry is corrected");
        autostart(r"C:\x.exe").set(true).unwrap();
        assert_eq!(entry().read().unwrap(), "\"C:\\x.exe\"");
        autostart(r"C:\new place\x.exe").correct().unwrap();
        assert_eq!(entry().read().unwrap(), "\"C:\\new place\\x.exe\"");
        // What the task manager does to switch it off, and then on again.
        let switch = |first: u8| {
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(entry().approved).unwrap();
            let mut bytes = vec![0; 12];
            bytes[0] = first;
            key.set_raw_value("importer-tray", &RegValue { bytes: bytes.into(), vtype: REG_BINARY }).unwrap();
        };
        switch(3);
        assert!(!autostart(r"C:\x.exe").is_on());
        autostart(r"C:\x.exe").correct().unwrap();
        assert!(!autostart(r"C:\x.exe").is_on(), "it was switched off on purpose");
        switch(2);
        assert!(autostart(r"C:\x.exe").is_on());
        switch(3);
        autostart(r"C:\x.exe").set(true).unwrap();
        assert!(autostart(r"C:\x.exe").is_on(), "ticking it has to work again");
        autostart(r"C:\x.exe").set(false).unwrap();
        assert!(!autostart(r"C:\x.exe").is_on());
    }
}
