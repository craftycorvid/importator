// SPDX-License-Identifier: GPL-3.0-or-later
//! The icon and its menu. Everything slow happens on other threads, which send events back here.
#![cfg_attr(windows, windows_subsystem = "windows")]

use chrono::Local;
use importer_tray::autostart::Autostart;
use importer_tray::icon;
use importer_tray::menu::{Item, REGIONS, RULESETS};
use importer_tray::picker::pick_folder;
use importer_tray::settings::{Settings, Store, configuration};
use importer_tray::status::{Status, describe};
use importer_tray::worker::{Command, Worker};
use std::error::Error;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, SystemTime};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// How long one download may take.
const TIMEOUT: Duration = Duration::from_secs(120);

enum Event {
    Click(Item),
    Status(Status),
    /// The folder picker was closed, with or without a choice.
    Picked(Result<Option<PathBuf>, String>),
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("importer-tray: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let configuration = configuration().ok_or("there is no configuration folder")?;
    let store = Store::new(&configuration);
    let Some(_lock) = store.lock()? else { return Ok(()) }; // another copy is running
    let (events, received) = events::channel();
    let mut app = App::start(store, Autostart::new(&configuration, std::env::current_exe()?), events)?;
    events::wait(&received, |event| app.handle(event));
    Ok(())
}

struct App {
    store: Store,
    settings: Settings,
    autostart: Autostart,
    worker: mpsc::Sender<Command>,
    events: events::Sender,
    tray: TrayIcon,
    menu: Entries,
    status: Status,
    /// Something this thread couldn't do. Shown instead of the status until the next click.
    note: Option<String>,
    picking: bool,
}

/// The menu entries that change.
struct Entries {
    status: MenuItem,
    /// The ones with a check mark.
    checks: Vec<(Item, CheckMenuItem)>,
}

impl App {
    fn start(store: Store, autostart: Autostart, events: events::Sender) -> Result<Self, Box<dyn Error>> {
        let settings = store.load();
        let mut note = None;
        if let Err(error) = autostart.correct() {
            note = Some(format!("Can't correct the startup entry: {}", error.kind()));
        }
        let (menu, entries) = build_menu()?;
        let status = Status { line: "Updating…".into(), alert: false };
        let tray = TrayIconBuilder::new()
            .with_id("importer-tray")
            .with_title("Importator")
            .with_tooltip(&status.line)
            .with_icon(picture(false)?)
            .with_menu(Box::new(menu))
            .build()?;

        let clicks = events.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some(item) = Item::from_id(&event.id.0) {
                clicks.send(Event::Click(item));
            }
        })));

        let (worker, commands) = mpsc::channel();
        let states = events.clone();
        let show = move |state: &_, now| states.send(Event::Status(describe(state, now, &Local)));
        let clock = || SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        // A different moment for every player, so that they don't all ask at once.
        let offset = RandomState::new().build_hasher().finish() % 3600;
        let running = Worker::new(settings.clone(), offset, TIMEOUT, Box::new(clock), Box::new(show));
        thread::spawn(|| running.run(commands));

        let first_start = settings.folder.is_none();
        let mut app =
            App { store, settings, autostart, worker, events, tray, menu: entries, status, note, picking: false };
        app.refresh();
        if first_start {
            app.pick_folder();
        }
        Ok(app)
    }

    /// Returns whether the program goes on.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Click(Item::Quit) => return false,
            Event::Click(item) => {
                self.note = None;
                self.click(item);
            }
            Event::Picked(result) => {
                self.picking = false;
                match result {
                    Ok(Some(folder)) => {
                        self.settings.folder = Some(folder);
                        self.settings_changed();
                    }
                    Ok(None) => {}
                    Err(error) => {
                        eprintln!("importer-tray: {error}");
                        self.note = Some("Can't open the desktop's folder picker".into());
                    }
                }
            }
            Event::Status(status) => {
                if status.alert != self.status.alert
                    && let Ok(icon) = picture(status.alert)
                {
                    let _ = self.tray.set_icon(Some(icon));
                }
                self.status = status;
            }
        }
        self.refresh();
        true
    }

    fn click(&mut self, item: Item) {
        match item {
            Item::UpdateNow => self.tell_worker(Command::UpdateNow),
            Item::Folder => self.pick_folder(),
            Item::Autostart => {
                if let Err(error) = self.autostart.set(!self.autostart.is_on()) {
                    self.note = Some(format!("Can't change the startup entry: {}", error.kind()));
                }
            }
            _ => {
                if self.settings.click(item) {
                    self.settings_changed();
                }
            }
        }
    }

    fn settings_changed(&mut self) {
        if let Err(error) = self.store.save(&self.settings) {
            self.note = Some(format!("Can't save the settings: {}", error.kind()));
        }
        self.tell_worker(Command::Settings(self.settings.clone()));
    }

    fn tell_worker(&self, command: Command) {
        self.worker.send(command).expect("the worker runs as long as the program");
    }

    /// Opens the system's folder picker, unless it is open already.
    fn pick_folder(&mut self) {
        if std::mem::replace(&mut self.picking, true) {
            return;
        }
        let events = self.events.clone();
        let near = self.settings.folder.clone();
        thread::spawn(move || {
            let picked = pick_folder("Choose the _forever_ folder of World of Warcraft", near.as_deref());
            events.send(Event::Picked(picked.map_err(|error| error.to_string())));
        });
    }

    /// Makes the menu show the current state. Clicked entries change their own check mark, which
    /// isn't always right.
    fn refresh(&mut self) {
        let line = self.note.as_ref().unwrap_or(&self.status.line);
        if self.menu.status.text() != *line {
            self.menu.status.set_text(line);
            let _ = self.tray.set_tooltip(Some(line));
        }
        for (item, entry) in &self.menu.checks {
            let checked = match item {
                Item::Region(region) => self.settings.region == Some(*region),
                Item::Ruleset(ruleset) => self.settings.rulesets.contains(ruleset),
                _ => self.autostart.is_on(),
            };
            if entry.is_checked() != checked {
                entry.set_checked(checked);
            }
        }
    }
}

fn build_menu() -> Result<(Menu, Entries), Box<dyn Error>> {
    let check = |item: Item, text: &str| (item, CheckMenuItem::with_id(item.id(), text, true, false, None));
    let plain = |item: Item, text| MenuItem::with_id(item.id(), text, true, None);
    let status = MenuItem::new("", false, None);
    let mut checks = Vec::new();

    let regions = Submenu::new("Region", true);
    for region in REGIONS {
        checks.push(check(Item::Region(region), &region.to_string()));
        regions.append(&checks.last().unwrap().1)?;
    }
    let rulesets = Submenu::new("Rulesets", true);
    for ruleset in RULESETS {
        checks.push(check(Item::Ruleset(ruleset), &ruleset.to_string()));
        rulesets.append(&checks.last().unwrap().1)?;
    }
    checks.push(check(Item::Autostart, "Start with the computer"));

    let menu = Menu::new();
    menu.append_items(&[
        &status,
        &PredefinedMenuItem::separator(),
        &plain(Item::UpdateNow, "Update now"),
        &plain(Item::Folder, "Game folder…"),
        &regions,
        &rulesets,
        &checks.last().unwrap().1,
        &PredefinedMenuItem::separator(),
        &MenuItem::new("Prices: Blizzard Entertainment", false, None),
        &plain(Item::Quit, "Quit"),
    ])?;
    Ok((menu, Entries { status, checks }))
}

fn picture(alert: bool) -> Result<Icon, tray_icon::BadIcon> {
    Icon::from_rgba(icon::draw(alert), icon::SIZE, icon::SIZE)
}

/// Carries events to the main thread. On Linux the icon lives on a thread of the library, so the
/// main thread only waits for them.
#[cfg(not(windows))]
mod events {
    use super::{Event, Receiver, mpsc};

    #[derive(Clone)]
    pub struct Sender(mpsc::Sender<Event>);

    pub fn channel() -> (Sender, Receiver<Event>) {
        let (sender, receiver) = mpsc::channel();
        (Sender(sender), receiver)
    }

    impl Sender {
        pub fn send(&self, event: Event) {
            let _ = self.0.send(event); // fails only while the program ends
        }
    }

    /// Passes on events until `handle` returns false.
    pub fn wait(events: &Receiver<Event>, mut handle: impl FnMut(Event) -> bool) {
        while events.recv().is_ok_and(&mut handle) {}
    }
}

/// On Windows the icon belongs to the main thread, which has to pass on its window messages. Each
/// event comes with a message that wakes it up.
#[cfg(windows)]
mod events {
    use super::{Event, Receiver, mpsc};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_APP,
    };

    #[derive(Clone)]
    pub struct Sender {
        events: mpsc::Sender<Event>,
        main_thread: u32,
    }

    /// Must be called on the main thread.
    pub fn channel() -> (Sender, Receiver<Event>) {
        let (events, receiver) = mpsc::channel();
        // SAFETY: the function has no requirements.
        (Sender { events, main_thread: unsafe { GetCurrentThreadId() } }, receiver)
    }

    impl Sender {
        pub fn send(&self, event: Event) {
            let _ = self.events.send(event); // fails only while the program ends
            // SAFETY: the message carries no pointers. If it gets lost, because a menu is open for
            // example, the event is handled together with the next message.
            unsafe { PostThreadMessageW(self.main_thread, WM_APP, 0, 0) };
        }
    }

    /// Passes on events until `handle` returns false.
    pub fn wait(events: &Receiver<Event>, mut handle: impl FnMut(Event) -> bool) {
        loop {
            for event in events.try_iter() {
                if !handle(event) {
                    return;
                }
            }
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writing, and only passed on after it was filled in.
            unsafe {
                if GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) <= 0 {
                    return; // asked to quit, or an error that would only repeat
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
