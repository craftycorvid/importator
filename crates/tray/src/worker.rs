// SPDX-License-Identifier: GPL-3.0-or-later
//! Updates the prices when it is time, and empties the file when it gets too old. Runs on its own
//! thread, so that a slow download never blocks the menu.

use crate::data::{Written, read_back, render};
use crate::folder::{self, GameFolder};
use crate::schedule::Schedule;
use crate::settings::Settings;
use crate::status::State;
use crate::update::{Choice, Problem, Updated, Updater};
use importator_format::{Region, day};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Days after which a file that couldn't be renewed is emptied. It holds 21 days, so its oldest
/// prices are 30 days old then, and Blizzard's terms don't allow keeping them longer.
const KEEP_DAYS: u32 = 10;

/// The time of day as a Unix time.
pub type Clock = Box<dyn Fn() -> u64 + Send>;

/// Gets every new state and the time it is from.
pub type Show = Box<dyn Fn(&State, u64) + Send>;

pub enum Command {
    Settings(Settings),
    UpdateNow,
}

pub struct Worker {
    settings: Settings,
    schedule: Schedule,
    updater: Updater,
    state: State,
    /// The folder and day for which the data file's age was last checked.
    aged: Option<(GameFolder, u32)>,
    clock: Clock,
    show: Show,
}

impl Worker {
    /// `offset` is how many seconds after the full hour updates happen.
    pub fn new(settings: Settings, offset: u64, timeout: Duration, clock: Clock, show: Show) -> Self {
        let (schedule, updater) = (Schedule::new(offset), Updater::new(timeout));
        Worker { settings, schedule, updater, state: State::default(), aged: None, clock, show }
    }

    /// Works until the sender is gone.
    pub fn run(mut self, commands: Receiver<Command>) {
        loop {
            self.tick();
            // Short waits, because they don't go on while the computer sleeps.
            match commands.recv_timeout(Duration::from_secs(60)) {
                Ok(command) => {
                    self.handle(command);
                    commands.try_iter().for_each(|command| self.handle(command));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    pub fn handle(&mut self, command: Command) {
        if let Command::Settings(settings) = command {
            self.settings = settings;
            self.aged = None;
        }
        self.schedule.hurry();
    }

    /// Does whatever is due.
    pub fn tick(&mut self) {
        let now = (self.clock)();
        match self.settings.choice() {
            Err(missing) => {
                self.state.missing = Some(missing);
                self.state.problem = None;
            }
            Ok(choice) => {
                self.state.missing = None;
                if self.schedule.is_due(now) {
                    self.update(&choice, now);
                }
            }
        }
        if let Some(Ok(folder)) = self.settings.folder.as_deref().map(GameFolder::find) {
            self.state.missing_addon = folder.missing_addon();
            self.check_age(folder, now);
        }
        (self.show)(&self.state, now);
    }

    fn update(&mut self, choice: &Choice, now: u64) {
        self.state.updating = true;
        (self.show)(&self.state, now);
        let result = self.updater.update(choice, now);
        self.state.updating = false;
        match result {
            Ok(Updated { new_addon, .. }) => {
                self.schedule.succeeded(now);
                self.state.updated = Some(now);
                self.state.restart = new_addon;
                self.state.problem = None;
                self.aged = None;
            }
            Err(problem) => {
                match problem {
                    Problem::Folder(folder::Problem::Busy) => self.schedule.was_busy(now),
                    _ => self.schedule.failed(now),
                }
                self.state.problem = Some(problem);
            }
        }
    }

    /// Notes how old the prices in the data file are, and empties it when it is too old. Once a day
    /// is enough, because only the day counts.
    fn check_age(&mut self, folder: GameFolder, now: u64) {
        let key = Some((folder, day(now)));
        if self.aged == key {
            return;
        }
        let Some((folder, today)) = &key else { return };
        let Some(text) = folder.data() else {
            self.state.snapshot = None;
            return;
        };
        let file = read_back(&text);
        self.state.snapshot = file.and_then(|file| file.snapshot);
        let expired = match file {
            Some(Written { at, snapshot }) => snapshot.is_some() && *today >= day(at) + KEEP_DAYS,
            None => true, // it could be of any age
        };
        if expired {
            let region = self.settings.region.unwrap_or(Region::Us); // doesn't matter without houses
            if let Err(problem) = folder.install(&render(region, &[], now)) {
                self.state.problem = Some(Problem::Folder(problem));
                return;
            }
            self.state.snapshot = None;
        }
        self.aged = key;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::tests::Site;
    use crate::data::tests::{NOW, reference};
    use crate::fake::{Fake, Reply};
    use crate::folder::tests::{Game, changes};
    use crate::settings::Missing;
    use importator_format::Ruleset;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    const MINUTE: u64 = 60;
    const HOUR: u64 = 3600;
    const DAY: u64 = 86_400;
    /// Updates happen 25 minutes after the full hour. `NOW` is a full hour.
    const OFFSET: u64 = 25 * MINUTE;

    struct Setup {
        game: Game,
        fake: Fake,
        now: Arc<AtomicU64>,
        states: Arc<Mutex<Vec<State>>>,
        worker: Worker,
    }

    impl Setup {
        fn settings(game: &Game, fake: &Fake) -> Settings {
            Settings {
                server: Some(fake.address.clone()),
                folder: Some(game.path("_forever_")),
                region: Some(Region::Us),
                rulesets: vec![Ruleset::PvP],
            }
        }
        fn new() -> Self {
            let (game, fake) = (Game::installed(), Fake::new(&Site::reference()));
            let settings = Self::settings(&game, &fake);
            Self::with(game, fake, settings)
        }
        fn with(game: Game, fake: Fake, settings: Settings) -> Self {
            let (now, states) = (Arc::new(AtomicU64::new(NOW)), Arc::new(Mutex::new(Vec::new())));
            let worker = start(settings, &now, &states);
            Setup { game, fake, now, states, worker }
        }
        /// Closes the app and starts it again.
        fn restart(&mut self) {
            self.worker = start(Self::settings(&self.game, &self.fake), &self.now, &self.states);
        }
        fn set_time(&self, now: u64) {
            self.now.store(now, Ordering::Relaxed);
        }
        fn tick_at(&mut self, now: u64) -> State {
            self.set_time(now);
            self.worker.tick();
            self.state()
        }
        fn state(&self) -> State {
            self.states.lock().unwrap().last().unwrap().clone()
        }
        /// The minutes after `from` at which the server was asked, with one look per minute.
        fn asked(&mut self, from: u64, minutes: u64) -> Vec<u64> {
            self.fake.take_requests();
            let mut found = Vec::new();
            for minute in 0..minutes {
                self.tick_at(from + minute * MINUTE);
                if !self.fake.take_requests().is_empty() {
                    found.push(minute);
                }
            }
            found
        }
        fn break_server(&self) {
            self.fake.set("manifest.json", Reply::Status(500));
        }
        fn repair_server(&self) {
            self.fake.publish(&Site::reference());
        }
        fn written(&self) -> Option<Written> {
            read_back(&self.game.data()?)
        }
    }

    fn start(settings: Settings, now: &Arc<AtomicU64>, states: &Arc<Mutex<Vec<State>>>) -> Worker {
        let (now, states) = (now.clone(), states.clone());
        Worker::new(
            settings,
            OFFSET,
            Duration::from_millis(500),
            Box::new(move || now.load(Ordering::Relaxed)),
            Box::new(move |state, _| states.lock().unwrap().push(state.clone())),
        )
    }

    #[test]
    fn the_first_update_happens_at_start() {
        let mut setup = Setup::new();
        let state = setup.tick_at(NOW);
        assert_eq!(setup.game.data().unwrap(), reference("Data.lua"));
        let snapshot = Some(NOW - 1800);
        assert_eq!(state, State { updated: Some(NOW), snapshot, restart: true, ..State::default() });
        assert!(setup.states.lock().unwrap()[0].updating, "the menu has to say so while it lasts");
        // The next update ends the request to restart the game.
        let state = setup.tick_at(NOW + OFFSET);
        assert_eq!(state, State { updated: Some(NOW + OFFSET), snapshot, ..State::default() });
    }

    #[test]
    fn updates_follow_the_timetable() {
        let mut setup = Setup::new();
        assert_eq!(setup.asked(NOW, 200), [0, 25, 85, 145]);
        // Asleep for three hours.
        assert_eq!(setup.asked(NOW + 7 * HOUR, 60), [0, 25]);
        setup.worker.handle(Command::UpdateNow);
        assert_eq!(setup.asked(NOW + 8 * HOUR, 10), [0]);
    }

    #[test]
    fn a_failure_is_shown_and_retried() {
        let mut setup = Setup::new();
        setup.tick_at(NOW);
        let before = setup.game.listing();
        setup.break_server();
        assert_eq!(setup.asked(NOW + OFFSET, 100), [0, 5, 15, 35, 75]);
        let state = setup.state();
        assert_eq!((state.problem, state.updated, state.updating), (Some(Problem::Server), Some(NOW), false));
        assert_eq!(state.snapshot, Some(NOW - 1800));
        assert_eq!(changes(&before, &setup.game.listing()), [""; 0]);

        setup.repair_server();
        setup.worker.handle(Command::UpdateNow);
        assert_eq!(setup.tick_at(NOW + 3 * HOUR).problem, None);
    }

    #[test]
    fn nothing_happens_until_everything_is_chosen() {
        let (game, fake) = (Game::installed(), Fake::new(&Site::reference()));
        let complete = Setup::settings(&game, &fake);
        let mut setup = Setup::with(game, fake, Settings::default());
        let before = setup.game.listing();
        for (settings, missing) in [
            (Settings::default(), Missing::Folder),
            (Settings { region: None, ..complete.clone() }, Missing::Region),
            (Settings { rulesets: vec![], ..complete.clone() }, Missing::Ruleset),
        ] {
            setup.worker.handle(Command::Settings(settings));
            setup.worker.handle(Command::UpdateNow);
            assert_eq!(setup.tick_at(NOW).missing, Some(missing));
        }
        assert_eq!(setup.fake.take_requests(), [""; 0]);
        assert_eq!(changes(&before, &setup.game.listing()), [""; 0]);

        setup.worker.handle(Command::Settings(complete));
        let state = setup.tick_at(NOW + 1);
        assert_eq!((state.missing, state.updated), (None, Some(NOW + 1)));
    }

    #[test]
    fn a_new_choice_is_followed_at_once() {
        let mut setup = Setup::new();
        setup.tick_at(NOW);
        let settings = Setup::settings(&setup.game, &setup.fake);
        setup.worker.handle(Command::Settings(Settings { region: Some(Region::Eu), ..settings }));
        setup.tick_at(NOW + 1);
        assert!(setup.game.data().unwrap().contains("region = \"EU\""));
    }

    #[test]
    fn missing_addons_and_unusable_folders_are_shown() {
        let mut setup = Setup::new();
        std::fs::remove_dir_all(setup.game.path("_forever_/Interface/AddOns/Auctionator")).unwrap();
        assert_eq!(setup.tick_at(NOW).missing_addon, Some("Auctionator"));
        setup.game.write("_forever_/Interface/AddOns/Auctionator/Auctionator.toc", "");
        assert_eq!(setup.tick_at(NOW + MINUTE).missing_addon, None, "noticed without an update");

        let settings = Setup::settings(&setup.game, &setup.fake);
        let folder = Some(setup.game.path("_retail_"));
        setup.worker.handle(Command::Settings(Settings { folder, ..settings }));
        let expected = Some(Problem::Folder(folder::Problem::NotTheGame));
        assert_eq!(setup.tick_at(NOW + 2 * MINUTE).problem, expected);
    }

    #[test]
    fn the_file_is_renewed_every_day_and_never_holds_more_than_21_days() {
        let mut setup = Setup::new();
        for hour in 0..24 * 25 {
            let now = NOW + hour * HOUR;
            setup.tick_at(now);
            let data = setup.game.data().unwrap();
            let written = read_back(&data).unwrap();
            assert!(importator_format::day(now) == importator_format::day(written.at), "not renewed in hour {hour}");
            let oldest = importator_format::day(now) - 20;
            for row in data.lines().filter(|line| line.starts_with('[')) {
                let mut fields = row.split(['{', '}']).nth(1).unwrap().splitn(3, ',');
                let seen: u32 = fields.nth(1).unwrap().parse().unwrap();
                let days = fields.next().map_or(1, |history| history.split(';').count()) as u32;
                assert!(seen + 1 - days >= oldest, "{row} in hour {hour}");
            }
        }
        assert_eq!(setup.written().unwrap().snapshot, None, "by now every price is too old");
    }

    #[test]
    fn a_file_that_cannot_be_renewed_is_emptied_on_the_tenth_day() {
        let mut setup = Setup::new();
        setup.tick_at(NOW);
        setup.break_server();
        let first = setup.written();
        let midnight = NOW - 12 * HOUR; // the start of the day it was written
        setup.tick_at(midnight + 10 * DAY - 1);
        assert_eq!(setup.written(), first);
        assert_eq!(setup.state().snapshot, Some(NOW - 1800));
        setup.tick_at(midnight + 10 * DAY);
        assert_eq!(setup.written(), Some(Written { at: midnight + 10 * DAY, snapshot: None }));
        assert_eq!(setup.state().snapshot, None);

        // An empty file is left alone, and filled again when the server is back.
        let before = setup.game.listing();
        setup.tick_at(midnight + 25 * DAY);
        assert_eq!(changes(&before, &setup.game.listing()), [""; 0]);
        setup.repair_server();
        setup.worker.handle(Command::UpdateNow);
        setup.set_time(NOW + DAY);
        assert!(setup.tick_at(NOW + DAY).snapshot.is_some());
    }

    #[test]
    fn an_old_file_is_emptied_right_after_a_start() {
        for (days, emptied) in [(9, false), (10, true), (300, true)] {
            let mut setup = Setup::new();
            setup.tick_at(NOW);
            setup.break_server();
            setup.restart();
            let state = setup.tick_at(NOW + days * DAY);
            assert_eq!(setup.written().unwrap().snapshot.is_none(), emptied, "after {days} days");
            assert_eq!(state.snapshot, if emptied { None } else { Some(NOW - 1800) }, "after {days} days");
        }
    }

    #[test]
    fn an_old_file_is_not_emptied_when_it_can_be_renewed() {
        let mut setup = Setup::new();
        setup.tick_at(NOW);
        setup.restart();
        setup.tick_at(NOW + 12 * DAY);
        assert_eq!(setup.written().unwrap(), Written { at: NOW + 12 * DAY, snapshot: Some(NOW - 1800) });
    }

    #[test]
    fn an_old_file_is_emptied_even_if_no_ruleset_is_chosen() {
        let mut setup = Setup::new();
        setup.tick_at(NOW);
        let settings = Setup::settings(&setup.game, &setup.fake);
        setup.worker.handle(Command::Settings(Settings { rulesets: vec![], ..settings }));
        setup.tick_at(NOW + 9 * DAY);
        assert!(setup.written().unwrap().snapshot.is_some());
        setup.tick_at(NOW + 10 * DAY);
        assert_eq!(setup.written().unwrap().snapshot, None);
    }

    #[test]
    fn a_file_of_unknown_age_is_emptied() {
        let mut setup = Setup::new();
        setup.break_server();
        GameFolder::find(&setup.game.path("_forever_")).unwrap().install("IMPORTATOR_DATA = {").unwrap();
        setup.tick_at(NOW);
        assert_eq!(setup.written(), Some(Written { at: NOW, snapshot: None }));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_the_game_is_reading_is_retried_every_minute() {
        use std::os::windows::fs::OpenOptionsExt;
        let mut setup = Setup::new();
        setup.tick_at(NOW);
        let path = setup.game.path("_forever_/Interface/AddOns/Importator_Data/Data.lua");
        let reading = std::fs::File::options().read(true).share_mode(1).open(path).unwrap();
        // On a new day the file has to be written again.
        assert_eq!(setup.asked(NOW + DAY, 4), [0, 1, 2, 3]);
        assert_eq!(setup.state().problem, Some(Problem::Folder(folder::Problem::Busy)));
        drop(reading);
        let state = setup.tick_at(NOW + DAY + 4 * MINUTE);
        assert_eq!((state.problem, state.updated), (None, Some(NOW + DAY + 4 * MINUTE)));
    }

    #[test]
    fn no_file_is_created_just_to_be_empty() {
        let mut setup = Setup::new();
        setup.break_server();
        let before = setup.game.listing();
        setup.tick_at(NOW);
        setup.tick_at(NOW + 20 * DAY);
        assert_eq!(changes(&before, &setup.game.listing()), [""; 0]);
    }
}
