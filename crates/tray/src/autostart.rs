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
        if on { self.entry.write(&self.contents()?) } else { self.entry.remove() }
    }

    /// Corrects an entry that points to where the program used to be.
    pub fn correct(&self) -> io::Result<()> {
        match self.entry.read() {
            Some(old) if old != self.contents()? => self.set(true),
            _ => Ok(()),
        }
    }

    fn contents(&self) -> io::Result<String> {
        let path = self.program.to_str().filter(|path| !path.contains(char::is_control));
        path.map(system::contents).ok_or_else(|| io::ErrorKind::InvalidFilename.into())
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

        /// `None` if there is none, or if other software has switched it off.
        pub fn read(&self) -> Option<String> {
            fs::read_to_string(&self.0).ok().filter(|text| !text.lines().any(|line| line.trim() == "Hidden=true"))
        }

        pub fn write(&self, contents: &str) -> io::Result<()> {
            fs::create_dir_all(self.0.parent().expect("the entry is in a folder"))?;
            fs::write(&self.0, contents)
        }

        pub fn remove(&self) -> io::Result<()> {
            match fs::remove_file(&self.0) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }

    pub fn contents(program: &str) -> String {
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
        format!(
            "[Desktop Entry]\nType=Application\nName=Importator\n\
             Comment=Keeps Auctionator's prices up to date\nExec=\"{path}\"\nTerminal=false\n"
        )
    }
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::path::Path;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const NAME: &str = "importer-tray";

    /// A key of the player's own part of the registry.
    pub struct Entry(pub String);

    impl Entry {
        pub fn new(_configuration: &Path) -> Self {
            Entry(r"Software\Microsoft\Windows\CurrentVersion\Run".into())
        }

        pub fn read(&self) -> Option<String> {
            RegKey::predef(HKEY_CURRENT_USER).open_subkey(&self.0).ok()?.get_value(NAME).ok()
        }

        pub fn write(&self, contents: &str) -> io::Result<()> {
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&self.0)?;
            key.set_value(NAME, &contents)
        }

        pub fn remove(&self) -> io::Result<()> {
            let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&self.0)?;
            match key.delete_value(NAME) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }

    pub fn contents(program: &str) -> String {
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
        let configuration = tempfile::tempdir().unwrap();
        autostart(&configuration, "/old/importer-tray").set(true).unwrap();
        let text = read(&configuration).unwrap() + "Hidden=true\n";
        fs::write(configuration.path().join("autostart/importer-tray.desktop"), &text).unwrap();
        let moved = autostart(&configuration, "/new/importer-tray");
        assert!(!moved.is_on());
        moved.correct().unwrap();
        assert_eq!(read(&configuration).unwrap(), text);
        moved.set(true).unwrap();
        assert!(moved.is_on());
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

    #[test]
    fn the_entry_is_added_corrected_and_removed() {
        let entry = || system::Entry(r"Software\importer-tray-test".into());
        let autostart = |program: &str| Autostart { entry: entry(), program: program.into() };
        autostart(r"C:\x.exe").set(false).unwrap();
        assert!(!autostart(r"C:\x.exe").is_on());
        autostart(r"C:\x.exe").correct().unwrap();
        assert!(!autostart(r"C:\x.exe").is_on(), "only an existing entry is corrected");
        autostart(r"C:\x.exe").set(true).unwrap();
        assert_eq!(entry().read().unwrap(), "\"C:\\x.exe\"");
        autostart(r"C:\new place\x.exe").correct().unwrap();
        assert_eq!(entry().read().unwrap(), "\"C:\\new place\\x.exe\"");
        autostart(r"C:\x.exe").set(false).unwrap();
        assert!(!autostart(r"C:\x.exe").is_on());
    }
}
