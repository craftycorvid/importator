// SPDX-License-Identifier: GPL-3.0-or-later
//! Whole runs against a fake API server.

mod fake;

use fake::{Fake, HOUSES, Reply, SECRET, TOKEN, commodities, list_path};
use importator_format::{Current, Manifest, Region};
use importer_server::{Config, Endpoints, Key, Summary, run};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

const HOUR: u64 = 3600;
const START: u64 = 1_577_836_800 + 2540 * 24 * HOUR + 12 * HOUR; // noon on 15 December 2026

struct Server {
    _root: tempfile::TempDir, // deletes the folder at the end
    fake: Fake,
    config: Config,
    log: String,
}

impl Server {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let fake = Fake::new(START);
        let config = Config {
            data: root.path().join("importator"),
            key: Key { id: "made-up-id".into(), secret: SECRET.into() },
            endpoints: Endpoints {
                login: format!("{}/token", fake.address),
                eu: format!("{}/eu", fake.address),
                us: format!("{}/us", fake.address),
            },
            timeout: Duration::from_millis(400),
            download_time: Duration::from_secs(30),
        };
        Server { _root: root, fake, config, log: String::new() }
    }

    fn run(&mut self, now: u64) -> Summary {
        let log = &mut self.log;
        run(&self.config, now, &mut |line| *log += &format!("{line}\n")).unwrap().expect("another run is active")
    }

    /// Every file below the data folder, with its contents.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(folder: &Path, root: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else {
                    let name = path.strip_prefix(root).unwrap().to_str().unwrap().to_string();
                    found.insert(name, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&self.config.data, &self.config.data, &mut found);
        found
    }

    fn manifest(&self) -> Manifest {
        serde_json::from_slice(&self.files()["public/v1/manifest.json"]).unwrap()
    }

    /// The published price of an item.
    fn price(&self, region: Region, house: u32, item: &str) -> Option<u64> {
        let manifest = self.manifest();
        let entry = manifest.houses.iter().find(|h| h.region == region && h.id == house)?;
        let file = &self.files()[&format!("public/v1/{}", entry.current)];
        let current: Current = serde_json::from_slice(file).unwrap();
        current.items.get(&item.parse().unwrap()).map(|price| price.price)
    }

    fn set(&self, region: &str, house: u32, kind: &str, reply: Reply) {
        self.fake.set(&list_path(region, house, kind), reply);
    }
}

#[test]
fn a_first_run_publishes_every_house_with_prices() {
    let mut server = Server::new();
    let summary = server.run(START + HOUR);
    assert_eq!((summary.checked, summary.new, summary.failed), (60, 60, 0));
    assert_eq!(server.manifest().houses.len(), 24);
    assert_eq!(server.price(Region::Us, 113, "113"), Some(100));
    assert_eq!(server.price(Region::Eu, 125, "125"), Some(100));

    let requests = server.fake.take_requests();
    assert_eq!((requests.len(), summary.requests), (63, 63));
    assert_eq!(requests[0].1["body"], "grant_type=client_credentials");
    for (path, headers) in &requests[1..] {
        let namespace = if path.starts_with("/eu/") { "dynamic-forever-eu" } else { "dynamic-forever-us" };
        assert_eq!(headers["battlenet-namespace"], namespace, "{path}");
        assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"), "{path}");
    }
    let line = "US 113 PvP Horde: new snapshot from Tue, 15 Dec 2026 12:00:00 GMT, 60 minutes old";
    assert_eq!(server.log.matches(line).count(), 1, "{}", server.log);
    assert!(server.log.contains("checked 60 lists, 60 new, 0 failed, 63 requests"), "{}", server.log);
}

#[test]
fn unchanged_and_older_lists_change_nothing() {
    let mut server = Server::new();
    server.run(START + HOUR);
    let before = server.files();

    let summary = server.run(START + HOUR + 300);
    assert_eq!((summary.checked, summary.new, summary.failed), (60, 0, 0));
    assert!(server.files() == before);
    let requests = server.fake.take_requests().into_iter().skip(63);
    let lists: Vec<_> = requests.filter(|(path, _)| path != "/token" && !path.ends_with("/auctions/")).collect();
    assert_eq!(lists.len(), 60);
    assert!(lists.into_iter().all(|(_, headers)| headers.contains_key("if-modified-since")));

    for older in [START, START - HOUR] {
        server.fake.set_every_list(&Reply::Always(older, commodities(&[(1, 1, 1)])));
        let summary = server.run(START + HOUR + 600);
        assert_eq!((summary.checked, summary.new, summary.failed), (60, 0, 0));
        assert!(server.files() == before);
    }
}

#[test]
fn one_failing_house_does_not_affect_the_others() {
    let newer = || commodities(&[(113, 1, 250)]);
    let failures = [
        ("an error", Reply::Status(500)),
        ("not found", Reply::Status(404)),
        ("a time-out", Reply::Silent),
        ("a cut-off list", Reply::CutOff(START + HOUR, newer())),
        ("no time", Reply::NoTime(newer())),
        ("a web page", Reply::Always(START + HOUR, "<html>Down for maintenance</html>".into())),
        ("an absurd price", Reply::Always(START + HOUR, commodities(&[(113, 1, u64::MAX)]))),
        ("an absurd quantity", Reply::Always(START + HOUR, commodities(&[(113, u64::MAX, 250)]))),
        ("a time in the future", Reply::Always(START + 30 * 24 * HOUR, newer())),
        ("a redirect", Reply::Redirect(list_path("us", 114, "commodities"))),
    ];
    for (name, failure) in failures {
        let mut server = Server::new();
        server.run(START + 60);
        server.set("us", 113, "commodities", failure);
        server.set("us", 114, "commodities", Reply::List(START + HOUR, commodities(&[(114, 1, 250)])));

        let summary = server.run(START + HOUR + 60);
        assert_eq!((summary.checked, summary.new, summary.failed), (59, 1, 1), "{name}");
        assert_eq!(server.price(Region::Us, 114, "114"), Some(250), "{name}");
        assert_eq!(server.price(Region::Us, 113, "113"), Some(100), "{name}");
        assert!(server.log.contains("US 113 PvP Horde: could not get the commodities"), "{name}: {}", server.log);

        server.set("us", 113, "commodities", Reply::List(START + HOUR, newer()));
        let summary = server.run(START + HOUR + 360);
        assert_eq!((summary.checked, summary.new, summary.failed), (60, 1, 0), "{name}");
        assert_eq!(server.price(Region::Us, 113, "113"), Some(250), "{name}");
    }
}

#[test]
fn a_refusal_ends_the_downloads_but_keeps_what_arrived() {
    for status in [429, 401] {
        let mut server = Server::new();
        server.set("eu", 113, "auctions", Reply::Status(status));
        let summary = server.run(START + HOUR);
        assert_eq!((summary.checked, summary.new, summary.failed), (6, 6, 54), "{status}");
        assert_eq!(server.fake.take_requests().len(), 9, "{status}"); // login, the EU house list, seven lists
        assert_eq!(server.manifest().houses.len(), 2, "{status}");
    }
    for login in [Reply::Status(401), Reply::Json("{}".into()), Reply::Silent] {
        let mut server = Server::new();
        server.fake.set("/token", login);
        let summary = server.run(START + HOUR);
        assert_eq!((summary.checked, summary.failed, summary.requests), (0, 60, 1));
        assert_eq!(server.fake.take_requests().len(), 1);
        assert!(server.log.contains("could not log in"), "{}", server.log);
    }
}

#[test]
fn a_silent_server_cannot_use_up_the_whole_run() {
    let mut server = Server::new();
    server.config.download_time = Duration::from_millis(1500);
    server.fake.set_every_list(&Reply::Silent);
    server.set("eu", 110, "commodities", Reply::List(START, commodities(&[(110, 1, 100)])));
    let started = Instant::now();
    let summary = server.run(START + HOUR);
    assert!(started.elapsed() < Duration::from_secs(4));
    assert_eq!((summary.checked, summary.failed), (1, 59));
    assert_eq!(server.price(Region::Eu, 110, "110"), Some(100));
    assert!(server.log.contains("out of time"), "{}", server.log);
}

#[test]
fn a_silent_region_does_not_hold_up_the_other() {
    let mut server = Server::new();
    server.config.download_time = Duration::from_millis(3000);
    server.fake.set("/eu/data/wow/ruleset/2/auctions/", Reply::Silent);
    for house in HOUSES {
        server.set("eu", house, "auctions", Reply::Silent);
        server.set("eu", house, "commodities", Reply::Silent);
    }
    let summary = server.run(START + HOUR);
    assert_eq!((summary.checked, summary.new, summary.failed), (30, 30, 30));
    assert_eq!(server.manifest().houses.len(), 12);
}

#[test]
fn replaced_files_are_deleted_even_when_publishing_fails() {
    let mut server = Server::new();
    server.run(START + 60);
    let first = server.manifest().houses[0].current.clone();
    server.fake.set_every_list(&Reply::List(START + HOUR, commodities(&[(1, 1, 250)])));
    server.run(START + HOUR + 60);

    // Stands in for a full disk: the next manifest cannot be written.
    std::fs::create_dir(server.config.data.join("public/v1/manifest.json.tmp")).unwrap();
    server.fake.set_every_list(&Reply::List(START + 25 * HOUR, commodities(&[(1, 1, 300)])));
    assert!(run(&server.config, START + 26 * HOUR, &mut |_| {}).is_err());
    assert!(!server.files().contains_key(&format!("public/v1/{first}")));
    assert_eq!(server.price(Region::Us, 113, "1"), Some(250)); // the old manifest and its files still work
}

#[test]
fn old_data_is_deleted_even_when_the_api_is_down() {
    let mut server = Server::new();
    server.run(START);
    server.fake.set("/token", Reply::Status(503));
    server.run(START + 27 * 24 * HOUR);
    assert_eq!(server.manifest().houses.len(), 24);
    server.run(START + 28 * 24 * HOUR);
    assert_eq!(server.manifest().houses.len(), 0);
    server.run(START + 29 * 24 * HOUR);
    let names = Vec::from_iter(server.files().into_keys().filter(|name| name.starts_with("public/")));
    assert_eq!(names, ["public/v1/manifest.json"]);
}

#[test]
fn one_run_after_a_break_is_enough_to_remove_old_data() {
    let mut server = Server::new();
    server.run(START);
    let day = 24 * HOUR;
    server.fake.set_every_list(&Reply::List(START + 27 * day, commodities(&[(1, 1, 250)])));
    server.run(START + 27 * day); // these files still have prices from the first day
    let old = server.manifest().houses[0].current.clone();
    server.run(START + 30 * day);
    assert!(!server.files().contains_key(&format!("public/v1/{old}")));
}

#[test]
fn a_list_that_is_already_too_old_is_not_stored() {
    let mut server = Server::new();
    let summary = server.run(START + 30 * 24 * HOUR);
    assert_eq!((summary.checked, summary.new, summary.failed), (60, 0, 0));
    assert!(server.files().keys().all(|name| !name.contains("current-")));
}

#[test]
fn a_second_run_during_the_first_changes_nothing() {
    let mut server = Server::new();
    server.set("eu", 110, "auctions", Reply::Silent);
    let config = server.config.clone();
    let second = std::thread::scope(|scope| {
        let first = scope.spawn(|| server.run(START + HOUR));
        while !config.data.join("prices.sqlite").exists() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut log = String::new();
        let second = run(&config, START + HOUR, &mut |line| log += line).unwrap();
        assert!(!first.is_finished(), "the first run ended too early for this test");
        assert!(log.contains("another run is active"), "{log}");
        assert_eq!(first.join().unwrap().requests, 63);
        second
    });
    assert!(second.is_none());
    assert_eq!(server.fake.take_requests().len(), 63);
}

#[test]
fn unknown_houses_and_bonus_ids_are_reported() {
    let mut server = Server::new();
    let path = "/us/data/wow/ruleset/2/auctions/";
    let index = HOUSES.iter().chain(&[126]).map(|id| format!(r#"{{"id":{id}}}"#)).collect::<Vec<_>>().join(",");
    server.fake.set(path, Reply::Json(format!(r#"{{"auctions":[{index}]}}"#)));
    let gear = r#"{"auctions":[{"id":1,"item":{"id":7,"bonus_lists":[99]},"buyout":5,"quantity":1}]}"#;
    for house in [110, 113] {
        server.set("us", house, "auctions", Reply::List(START, gear.into()));
    }
    let summary = server.run(START + HOUR);
    assert_eq!(summary.failed, 0);
    assert_eq!(server.log.matches("US has an auction house this program does not know: 126").count(), 1);
    assert_eq!(server.log.matches("unknown bonus IDs, run tools/update_suffixes.py: 99").count(), 1, "{}", server.log);

    // The list of houses is only a check, so its failure does not count.
    server.fake.set(path, Reply::Status(500));
    assert_eq!(server.run(START + HOUR).failed, 0);
}

#[test]
fn the_secret_and_token_are_never_written_anywhere() {
    let mut server = Server::new();
    server.run(START);
    for reply in [Reply::Status(500), Reply::Status(401), Reply::Redirect("/elsewhere".into()), Reply::Status(429)] {
        server.fake.set_every_list(&reply);
        server.run(START + 300);
    }
    for login in [
        Reply::Status(401),
        Reply::Redirect("/elsewhere".into()),
        Reply::Json(format!(r#"{{"access_token":["{TOKEN}"]}}"#)),
        Reply::Json(format!(r#"{{"access_token":"{TOKEN}""#)),
    ] {
        server.fake.set("/token", login);
        server.run(START + 600);
    }
    assert!(server.fake.take_requests().iter().all(|(path, _)| path != "/elsewhere"));

    let encoded = "bWFkZS11cC1pZDptYWRlLXVwLXNlY3JldC00NzEx"; // base64 of made-up-id:made-up-secret-4711
    let mut written = server.files();
    written.insert("the log".into(), server.log.clone().into_bytes());
    written.insert("debug output".into(), format!("{:?}", server.config).into_bytes());
    for (name, bytes) in written {
        for secret in [SECRET, TOKEN, encoded] {
            assert!(!bytes.windows(secret.len()).any(|part| part == secret.as_bytes()), "{secret} is in {name}");
        }
    }
}
