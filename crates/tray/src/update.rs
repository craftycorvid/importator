// SPDX-License-Identifier: GPL-3.0-or-later
//! One complete update: download what is new, check it, and write it into the game's folder.

use crate::check::{self, Refused};
use crate::data::{HouseData, read_back, render};
use crate::folder::{self, GameFolder};
use importator_format::{Current, History, ManifestHouse, Region, Ruleset, day};
use rustls::crypto::CryptoProvider;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use ureq::Agent;
use ureq::http::{StatusCode, Uri};
use ureq::tls::TlsConfig;

/// The address of the folder with the published files, ending in a slash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server(String);

impl Server {
    /// Plain HTTP is only accepted for this computer itself, because anyone on the way could change
    /// what it delivers.
    pub fn parse(address: &str) -> Option<Self> {
        let uri: Uri = address.parse().ok()?;
        let authority = uri.authority()?;
        let host = authority.host().trim_start_matches('[').trim_end_matches(']');
        let this_computer = host == "localhost" || host.parse().is_ok_and(|ip: IpAddr| ip.is_loopback());
        let safe = uri.scheme_str() == Some("https") || uri.scheme_str() == Some("http") && this_computer;
        if !safe || host.is_empty() || authority.as_str().contains('@') || uri.query().is_some() {
            return None;
        }
        Some(Server(format!("{}/", address.trim_end_matches('/'))))
    }
}

/// Everything an update needs to know from the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub server: Server,
    /// As the player chose it, so it may not be the game's folder.
    pub folder: PathBuf,
    pub region: Region,
    pub rulesets: Vec<Ruleset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No answer, or an error instead of a file.
    Server,
    Refused(Refused),
    Folder(folder::Problem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Updated {
    /// The oldest snapshot of the chosen houses. `None` when the server has none of them.
    pub snapshot: Option<u64>,
    /// Whether `Data.lua` was written.
    pub written: bool,
    /// Whether the game has to be restarted once to find the new addon.
    pub new_addon: bool,
}

impl From<Refused> for Problem {
    fn from(refused: Refused) -> Self {
        Problem::Refused(refused)
    }
}

impl From<folder::Problem> for Problem {
    fn from(problem: folder::Problem) -> Self {
        Problem::Folder(problem)
    }
}

/// The usual library, aws-lc, needs a C compiler for musl to get into a static Linux program. This
/// one builds with plain Clang.
#[expect(deprecated, reason = "it only lacks post-quantum secrecy, and published prices are no secret")]
fn encryption() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// What decides the contents of `Data.lua`, apart from the time it was written.
#[derive(PartialEq)]
struct Contents {
    folder: GameFolder,
    region: Region,
    houses: Vec<ManifestHouse>,
    day: u32,
}

pub struct Updater {
    agent: Agent,
    /// Checked files by their name. A file never changes without getting a new name.
    current: HashMap<String, Arc<Current>>,
    history: HashMap<String, Arc<History>>,
    /// What the last written file contains, and when it was written.
    last: Option<(Contents, u64)>,
}

impl Updater {
    /// Gives up on a file after `timeout`.
    pub fn new(timeout: Duration) -> Self {
        let agent = Agent::config_builder()
            .tls_config(TlsConfig::builder().unversioned_rustls_crypto_provider(encryption().into()).build())
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .user_agent(concat!("importer-tray/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Updater { agent, current: HashMap::new(), history: HashMap::new(), last: None }
    }

    pub fn update(&mut self, choice: &Choice, now: u64) -> Result<Updated, Problem> {
        let folder = GameFolder::find(&choice.folder)?;
        folder.check()?;
        let houses = self.houses(choice, now)?;
        let snapshot = houses.iter().map(|house| house.current.snapshot).min();

        let contents = Contents {
            folder: folder.clone(),
            region: choice.region,
            houses: houses.iter().map(|data| data.house.clone()).collect(),
            day: day(now),
        };
        if let Some((last, written)) = &self.last
            && *last == contents
            && folder.data().and_then(|text| read_back(&text)).is_some_and(|file| file.at == *written)
        {
            return Ok(Updated { snapshot, written: false, new_addon: false });
        }
        let new_addon = folder.install(&render(choice.region, &houses.iter().collect::<Vec<_>>(), now))?;
        self.last = Some((contents, now));
        Ok(Updated { snapshot, written: true, new_addon })
    }

    /// The checked files of the chosen houses.
    fn houses(&mut self, choice: &Choice, now: u64) -> Result<Vec<HouseData>, Problem> {
        let manifest = check::manifest(&self.download(&choice.server, "manifest.json", check::MANIFEST_SIZE)?)?;
        let is_chosen =
            |house: &ManifestHouse| house.region == choice.region && choice.rulesets.contains(&house.ruleset);
        let houses: Vec<_> = manifest.houses.into_iter().filter(is_chosen).collect();
        self.current.retain(|path, _| houses.iter().any(|house| house.current == *path));
        self.history.retain(|path, _| houses.iter().any(|house| house.history == *path));

        let mut found = Vec::new();
        for house in houses {
            if !self.current.contains_key(&house.current) {
                let bytes = self.download(&choice.server, &house.current, check::FILE_SIZE)?;
                let file = check::current(&bytes, &house, now)?;
                self.current.insert(house.current.clone(), file.into());
            }
            if !self.history.contains_key(&house.history) {
                let bytes = self.download(&choice.server, &house.history, check::FILE_SIZE)?;
                let file = check::history(&bytes, &house)?;
                self.history.insert(house.history.clone(), file.into());
            }
            let (current, history) = (self.current[&house.current].clone(), self.history[&house.history].clone());
            let data = HouseData { house, current, history };
            check::pair(&data)?;
            found.push(data);
        }
        Ok(found)
    }

    /// `path` must have been checked: it becomes part of the address.
    fn download(&self, Server(address): &Server, path: &str, limit: u64) -> Result<Vec<u8>, Problem> {
        let mut request = self.agent.get(format!("{address}{path}"));
        if address.starts_with("http:") {
            request = request.config().proxy(None).build(); // it never leaves this computer
        }
        let response = request.call().map_err(|_| Problem::Server)?;
        if response.status() != StatusCode::OK {
            return Err(Problem::Server);
        }
        response.into_body().into_with_config().limit(limit).read_to_vec().map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => Refused::Bad("a file is too large").into(),
            _ => Problem::Server,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::tests::Site;
    use crate::data::tests::{NOW, reference};
    use crate::fake::{Fake, Reply};
    use crate::folder::tests::{Game, changes};
    use importator_format::FileKind;
    use std::fs;

    const DAY: u64 = 86_400;
    const SNAPSHOT: u64 = NOW - 1800;

    struct Setup {
        game: Game,
        fake: Fake,
        site: Site,
        updater: Updater,
        choice: Choice,
    }

    impl Setup {
        fn new() -> Self {
            let (game, site) = (Game::installed(), Site::reference());
            let fake = Fake::new(&site);
            let choice = Choice {
                server: Server::parse(&fake.address).unwrap(),
                folder: game.path("_forever_"),
                region: Region::Us,
                rulesets: vec![Ruleset::PvP],
            };
            Setup { game, fake, site, updater: Updater::new(Duration::from_millis(500)), choice }
        }
        fn update(&mut self, now: u64) -> Result<Updated, Problem> {
            self.updater.update(&self.choice, now)
        }
        fn path(&self, id: u32, kind: FileKind) -> String {
            self.site.path(id, kind)
        }
        /// New prices for US house 113.
        fn publish_new_price(&mut self, price: u64) {
            self.site.change(FileKind::Current, |contents| {
                let mut file: Current = serde_json::from_slice(&contents).unwrap();
                file.items.get_mut(&importator_format::Key::plain(2592)).unwrap().price = price;
                serde_json::to_vec(&file).unwrap()
            });
            self.fake.publish(&self.site);
        }
    }

    #[test]
    fn published_files_become_the_games_data() {
        let mut setup = Setup::new();
        let updated = Updated { snapshot: Some(SNAPSHOT), written: true, new_addon: true };
        assert_eq!(setup.update(NOW), Ok(updated));
        assert_eq!(setup.game.data().unwrap(), reference("Data.lua"));
        let mut expected = vec!["manifest.json".to_string()];
        for id in [110, 113, 116] {
            expected.extend([setup.path(id, FileKind::Current), setup.path(id, FileKind::History)]);
        }
        assert_eq!(setup.fake.take_requests(), expected, "only the chosen houses");
    }

    #[test]
    fn unchanged_files_are_not_downloaded_or_written_again() {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        let before = setup.game.listing();
        setup.fake.take_requests();
        let updated = Updated { snapshot: Some(SNAPSHOT), written: false, new_addon: false };
        assert_eq!(setup.update(NOW + 3600), Ok(updated));
        assert_eq!(setup.fake.take_requests(), ["manifest.json"]);
        assert_eq!(changes(&before, &setup.game.listing()), [""; 0]);
    }

    #[test]
    fn only_changed_files_are_downloaded() {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        setup.fake.take_requests();
        setup.publish_new_price(777);
        assert!(setup.update(NOW + 3600).unwrap().written);
        assert_eq!(setup.fake.take_requests(), ["manifest.json".into(), setup.path(113, FileKind::Current)]);
        let expected = reference("Data.lua").replace("[2592]={700,", "[2592]={777,");
        assert_eq!(setup.game.data().unwrap(), expected.replace(&NOW.to_string(), &(NOW + 3600).to_string()));
    }

    #[test]
    fn a_new_day_drops_the_oldest_one() {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        assert!(setup.game.data().unwrap().contains("[2592]="), "last seen on the oldest day");
        assert!(setup.update(NOW + DAY).unwrap().written);
        assert!(!setup.game.data().unwrap().contains("[2592]="));
    }

    #[test]
    fn a_deleted_file_is_written_again() {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        fs::remove_dir_all(setup.game.path("_forever_/Interface/AddOns/Importator_Data")).unwrap();
        let updated = Updated { snapshot: Some(SNAPSHOT), written: true, new_addon: true };
        assert_eq!(setup.update(NOW), Ok(updated));
        assert!(setup.game.data().is_some());
    }

    #[test]
    fn other_choices_are_written_at_once() {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        setup.fake.take_requests();
        setup.choice.rulesets = vec![Ruleset::Normal, Ruleset::PvP];
        assert!(setup.update(NOW).unwrap().written);
        assert_eq!(setup.fake.take_requests().len(), 3, "only the new house");
        assert!(setup.game.data().unwrap().contains("{ id = 111, ruleset = \"Normal\""));

        setup.choice.region = Region::Eu;
        assert!(setup.update(NOW).unwrap().written);
        let data = setup.game.data().unwrap();
        assert!(data.contains("region = \"EU\"") && !data.contains("id = 110"), "{data}");

        let other = Game::installed();
        setup.choice.folder = other.path("_forever_");
        assert!(setup.update(NOW).unwrap().new_addon);
        assert_eq!(other.data().unwrap(), data);
    }

    #[test]
    fn a_ruleset_without_prices_gives_an_empty_file() {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        setup.choice.rulesets = vec![Ruleset::Hardcore];
        assert_eq!(setup.update(NOW), Ok(Updated { snapshot: None, written: true, new_addon: false }));
        assert!(!setup.game.data().unwrap().contains("{ id ="));
    }

    /// Runs an update that has to fail after `change`, and one that works again after that.
    fn fails(what: &str, change: impl FnOnce(&mut Setup), expected: Problem) {
        let mut setup = Setup::new();
        setup.update(NOW).unwrap();
        setup.publish_new_price(777);
        let before = setup.game.listing();
        change(&mut setup);
        assert_eq!(setup.update(NOW + 3600), Err(expected), "{what}");
        assert_eq!(changes(&before, &setup.game.listing()), [""; 0], "{what}");
        setup.fake.publish(&setup.site);
        setup.choice.server = Server::parse(&setup.fake.address).unwrap();
        assert!(setup.update(NOW + 7200).unwrap().written, "no new prices after {what}");
        assert!(setup.game.data().unwrap().contains("[2592]={777,"), "no new prices after {what}");
    }

    #[test]
    fn a_failing_server_leaves_the_prices_in_place() {
        for manifest in [true, false] {
            let set = |reply: Reply| {
                move |setup: &mut Setup| {
                    let path = if manifest { "manifest.json".into() } else { setup.path(113, FileKind::Current) };
                    setup.fake.set(&path, reply);
                }
            };
            fails("an error", set(Reply::Status(500)), Problem::Server);
            fails("a missing file", set(Reply::Status(404)), Problem::Server);
            fails("no answer", set(Reply::Silent), Problem::Server);
            fails("a broken connection", set(Reply::CutOff(vec![b' '; 1000])), Problem::Server);
            fails("not a 200", set(Reply::Status(204)), Problem::Server);
        }
        let unreachable = |setup: &mut Setup| setup.choice.server = Server::parse("http://127.0.0.1:1/v1/").unwrap();
        fails("an unreachable server", unreachable, Problem::Server);
    }

    #[test]
    fn redirects_are_not_followed() {
        let elsewhere = Fake::new(&Site::reference());
        for manifest in [true, false] {
            let redirect = |setup: &mut Setup| {
                let path = if manifest { "manifest.json".into() } else { setup.path(113, FileKind::Current) };
                setup.fake.set(&path, Reply::Redirect(format!("{}{path}", elsewhere.address)));
            };
            fails("a redirect", redirect, Problem::Server);
        }
        assert_eq!(elsewhere.take_requests(), [""; 0]);
    }

    #[test]
    fn files_beyond_the_size_limits_are_refused() {
        let refused = Problem::Refused(Refused::Bad("a file is too large"));
        for (manifest, size) in [(true, 1_000_001), (false, 30_000_001)] {
            for reply in [Reply::File, Reply::Compressed] {
                let large = |setup: &mut Setup| {
                    let path = if manifest { "manifest.json".into() } else { setup.path(113, FileKind::Current) };
                    setup.fake.set(&path, reply(vec![b' '; size]));
                };
                fails("a large file", large, refused.clone());
            }
        }
    }

    #[test]
    fn compressed_files_are_read() {
        let mut setup = Setup::new();
        for (path, contents) in &setup.site.0 {
            setup.fake.set(path, Reply::Compressed(contents.clone()));
        }
        setup.update(NOW).unwrap();
        assert_eq!(setup.game.data().unwrap(), reference("Data.lua"));
    }

    #[test]
    fn refused_files_leave_the_prices_in_place() {
        let damaged = |setup: &mut Setup| {
            let path = setup.path(113, FileKind::Current);
            setup.fake.set(&path, Reply::File(b"os.exit()".into()));
        };
        fails("wrong contents", damaged, Problem::Refused(Refused::Bad("a file doesn't match its name")));
        let newer = |setup: &mut Setup| setup.fake.set("manifest.json", Reply::File(br#"{"format":2}"#.into()));
        fails("a newer format", newer, Problem::Refused(Refused::TooNew));
        let other_day = |setup: &mut Setup| {
            let mut site = setup.site.clone();
            site.change(FileKind::History, |contents| {
                String::from_utf8(contents).unwrap().replace(r#""day":2539"#, r#""day":2538"#).into_bytes()
            });
            setup.fake.publish(&site);
        };
        let expected = Problem::Refused(Refused::Bad("a house's files are from different days"));
        fails("files from different days", other_day, expected);
    }

    #[test]
    fn finished_downloads_are_kept_after_a_failure() {
        let mut setup = Setup::new();
        let path = setup.path(116, FileKind::History);
        setup.fake.set(&path, Reply::Status(500));
        assert_eq!(setup.update(NOW), Err(Problem::Server));
        assert_eq!(setup.game.data(), None);
        setup.fake.take_requests();
        setup.fake.publish(&setup.site);
        setup.update(NOW).unwrap();
        assert_eq!(setup.fake.take_requests(), ["manifest.json".into(), path]);
    }

    #[test]
    fn old_downloads_are_forgotten() {
        let mut setup = Setup::new();
        for price in 1..5 {
            setup.publish_new_price(price);
            setup.update(NOW).unwrap();
        }
        assert_eq!((setup.updater.current.len(), setup.updater.history.len()), (3, 3));
    }

    #[test]
    fn nothing_is_downloaded_without_a_usable_folder() {
        let mut setup = Setup::new();
        setup.choice.folder = setup.game.path("_retail_");
        assert_eq!(setup.update(NOW), Err(Problem::Folder(folder::Problem::NotTheGame)));
        assert_eq!(setup.fake.take_requests(), [""; 0]);
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_downloaded_for_a_linked_folder() {
        let mut setup = Setup::new();
        let addon = setup.game.path("_forever_/Interface/AddOns/Importator_Data");
        std::os::unix::fs::symlink(setup.game.disk.path(), addon).unwrap();
        assert_eq!(setup.update(NOW), Err(Problem::Folder(folder::Problem::Link("Importator_Data"))));
        assert_eq!(setup.fake.take_requests(), [""; 0]);
    }

    #[test]
    fn only_https_and_this_computer_are_accepted() {
        for (address, expected) in [
            ("https://prices.example/v1", "https://prices.example/v1/"),
            ("https://prices.example", "https://prices.example/"),
            ("https://prices.example:8443/a/b/", "https://prices.example:8443/a/b/"),
            ("http://127.0.0.1:8642/v1/", "http://127.0.0.1:8642/v1/"),
            ("http://localhost:8642/v1", "http://localhost:8642/v1/"),
            ("http://[::1]:8642/v1/", "http://[::1]:8642/v1/"),
        ] {
            assert_eq!(Server::parse(address), Some(Server(expected.into())), "{address}");
        }
        for address in [
            "",
            "prices.example",
            "/v1/",
            "http://prices.example/v1/",
            "http://192.168.1.2/v1/",
            "http://0.0.0.0/v1/",
            "http://127.0.0.1.prices.example/",
            "http://localhost.prices.example/",
            "http://localhost@prices.example/",
            "http://127.0.0.1:80@prices.example/",
            "https://name:word@prices.example/",
            "https://prices.example/v1/?x=1",
            "https://",
            "ftp://127.0.0.1/",
            "file:///etc/",
        ] {
            assert_eq!(Server::parse(address), None, "{address}");
        }
    }
}
