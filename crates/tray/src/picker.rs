// SPDX-License-Identifier: GPL-3.0-or-later
//! The system's own dialog for choosing a folder.

use std::error::Error;
use std::path::{Path, PathBuf};

/// Waits until the player has chosen a folder or closed the dialog. It starts in `near`, or in the
/// closest folder above it that still exists.
pub fn pick_folder(title: &str, near: Option<&Path>) -> Result<Option<PathBuf>, Box<dyn Error + Send + Sync>> {
    system::pick(title, near.and_then(existing))
}

fn existing(path: &Path) -> Option<&Path> {
    path.ancestors().find(|folder| folder.is_dir())
}

#[cfg(windows)]
mod system {
    use super::*;

    pub fn pick(title: &str, near: Option<&Path>) -> Result<Option<PathBuf>, Box<dyn Error + Send + Sync>> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(near) = near {
            dialog = dialog.set_directory(near);
        }
        Ok(dialog.pick_folder())
    }
}

/// The desktop portal opens the dialog. The usual library for that, rfd, loads another library while
/// it runs, which a static program can't do.
#[cfg(not(windows))]
mod system {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::sync::atomic::{AtomicU32, Ordering};
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedValue, Value};

    pub fn pick(title: &str, near: Option<&Path>) -> Result<Option<PathBuf>, Box<dyn Error + Send + Sync>> {
        Ok(ask(&Connection::session()?, title, near)?)
    }

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";

    pub fn ask(bus: &Connection, title: &str, near: Option<&Path>) -> zbus::Result<Option<PathBuf>> {
        // The portal answers with a signal, possibly before the call returns. So the program has to
        // listen first, under a name that both sides can work out.
        static ASKED: AtomicU32 = AtomicU32::new(0);
        let token = format!("importer_tray_{}", ASKED.fetch_add(1, Ordering::Relaxed));
        let sender = bus.unique_name().map_or("", |name| name.trim_start_matches(':')).replace('.', "_");
        let request = format!("{PATH}/request/{sender}/{token}");
        let request = Proxy::new(bus, PORTAL, request, "org.freedesktop.portal.Request")?;
        let mut answers = request.receive_signal("Response")?;

        let mut options = HashMap::from([("handle_token", Value::from(token)), ("directory", Value::from(true))]);
        if let Some(near) = near {
            let path = [near.as_os_str().as_bytes(), b"\0"].concat();
            options.insert("current_folder", Value::from(path));
        }
        let chooser = Proxy::new(bus, PORTAL, PATH, "org.freedesktop.portal.FileChooser")?;
        chooser.call_method("OpenFile", &("", title, options))?;

        let answer = answers.next().ok_or_else(|| zbus::Error::Failure("the desktop went away".into()))?;
        let (response, mut results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
        if response != 0 {
            return Ok(None); // closed without a choice
        }
        let uris = results.remove("uris").map(Vec::<String>::try_from).transpose()?.unwrap_or_default();
        Ok(uris.first().and_then(|uri| path(uri)))
    }

    /// The path in a `file:///` address.
    pub fn path(uri: &str) -> Option<PathBuf> {
        let mut rest = uri.strip_prefix("file://").filter(|path| path.starts_with('/'))?.bytes();
        let mut path = Vec::new();
        while let Some(byte) = rest.next() {
            path.push(match byte {
                b'%' => {
                    let digits = [rest.next()?, rest.next()?].map(|digit| char::from(digit).to_digit(16));
                    (digits[0]? * 16 + digits[1]?) as u8
                }
                _ => byte,
            });
        }
        (!path.contains(&0)).then(|| OsString::from_vec(path).into())
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};
    use zbus::blocking::{Connection, connection};
    use zbus::message::Header;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    /// A message bus of its own, so that no test opens a real dialog.
    struct Bus {
        process: Child,
        address: String,
        _files: tempfile::TempDir,
    }

    impl Bus {
        fn start() -> Self {
            let files = tempfile::tempdir().unwrap();
            let config = files.path().join("bus.conf");
            let listen = files.path().display();
            let text = format!(
                r#"<busconfig><type>session</type><listen>unix:dir={listen}</listen><policy context="default">
                <allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>"#
            );
            std::fs::write(&config, text).unwrap();
            let mut process = Command::new("dbus-daemon")
                .args(["--nofork", "--print-address"])
                .arg(format!("--config-file={}", config.display()))
                .stdout(Stdio::piped())
                .spawn()
                .expect("this test needs dbus-daemon");
            let mut address = String::new();
            BufReader::new(process.stdout.take().unwrap()).read_line(&mut address).unwrap();
            Bus { process, address: address.trim().into(), _files: files }
        }
        fn connect(&self) -> connection::Builder<'_> {
            connection::Builder::address(self.address.as_str()).unwrap()
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }

    type Asked = Arc<Mutex<Vec<(String, HashMap<String, OwnedValue>)>>>;

    /// Answers every request at once, even before the call returns, which real portals may do too.
    struct Portal {
        response: u32,
        uris: Vec<&'static str>,
        asked: Asked,
    }

    #[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
    impl Portal {
        async fn open_file(
            &self,
            #[zbus(header)] header: Header<'_>,
            #[zbus(connection)] bus: &zbus::Connection,
            _parent: String,
            title: String,
            options: HashMap<String, OwnedValue>,
        ) -> OwnedObjectPath {
            let sender = header.sender().unwrap().trim_start_matches(':').replace('.', "_");
            let token = String::try_from(options["handle_token"].clone()).unwrap();
            let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
            self.asked.lock().unwrap().push((title, options));
            let results = HashMap::from([("uris", Value::from(self.uris.clone()))]);
            let (to, interface) = (header.sender().cloned(), "org.freedesktop.portal.Request");
            bus.emit_signal(to, request.as_str(), interface, "Response", &(self.response, results)).await.unwrap();
            ObjectPath::try_from(request).unwrap().into()
        }
    }

    /// What the program understands when the portal gives this answer, and what the portal was asked.
    fn answer(response: u32, uris: &[&'static str], near: Option<&Path>) -> (Option<PathBuf>, Asked) {
        let (bus, asked) = (Bus::start(), Asked::default());
        let portal = Portal { response, uris: uris.to_vec(), asked: asked.clone() };
        let path = "/org/freedesktop/portal/desktop";
        let _portal: Connection = bus
            .connect()
            .serve_at(path, portal)
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .build()
            .unwrap();
        let client = bus.connect().build().unwrap();
        (system::ask(&client, "Choose", near).unwrap(), asked)
    }

    #[test]
    fn the_chosen_folder_is_returned() {
        let (chosen, asked) = answer(0, &["file:///games/World%20of%20Warcraft/_forever_"], Some(Path::new("/tmp")));
        assert_eq!(chosen, Some("/games/World of Warcraft/_forever_".into()));
        let asked = asked.lock().unwrap();
        let (title, options) = &asked[0];
        assert_eq!(title, "Choose");
        assert_eq!(bool::try_from(&options["directory"]), Ok(true));
        assert_eq!(Vec::<u8>::try_from(options["current_folder"].clone()).unwrap(), b"/tmp\0");
    }

    #[test]
    fn a_closed_dialog_changes_nothing() {
        assert_eq!(answer(1, &["file:///games"], None).0, None);
        assert_eq!(answer(2, &[], None).0, None);
        assert_eq!(answer(0, &[], None).0, None);
    }

    #[test]
    fn the_dialog_starts_in_a_folder_that_exists() {
        let disk = tempfile::tempdir().unwrap();
        assert_eq!(existing(disk.path()), Some(disk.path()));
        assert_eq!(existing(&disk.path().join("moved/_forever_")), Some(disk.path()));
        assert_eq!(existing(Path::new("")), None);
    }

    #[test]
    fn a_desktop_without_a_portal_is_an_error() {
        let bus = Bus::start();
        assert!(system::ask(&bus.connect().build().unwrap(), "Choose", None).is_err());
    }

    #[test]
    fn addresses_become_paths() {
        let path = |uri| system::path(uri).map(|path| path.to_str().unwrap().to_string());
        assert_eq!(path("file:///a%20b/%C3%A4").unwrap(), "/a b/ä");
        assert_eq!(path("file:///100%25").unwrap(), "/100%");
        for bad in ["", "/a", "file://", "file://host/a", "https://x/a", "file:///a%2", "file:///a%zz", "file:///a%00"]
        {
            assert_eq!(path(bad), None, "{bad}");
        }
    }
}
