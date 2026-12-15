// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu's first line, and whether the icon shows a problem.

use crate::check::Refused;
use crate::folder::Problem as Folder;
use crate::settings::Missing;
use crate::update::Problem;
use chrono::{DateTime, TimeZone};
use std::fmt::Display;

/// What the worker knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub missing: Option<Missing>,
    pub updating: bool,
    /// When the last update worked.
    pub updated: Option<u64>,
    /// The oldest snapshot in the game's data file. `None` when it has no prices.
    pub snapshot: Option<u64>,
    /// Why the last update didn't work.
    pub problem: Option<Problem>,
    /// An addon that isn't installed.
    pub missing_addon: Option<&'static str>,
    /// The game has to be restarted once to find the new addon.
    pub restart: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub line: String,
    pub alert: bool,
}

/// Prices older than this are called old.
const OLD: u64 = 6 * 3600;

pub fn describe<Z: TimeZone>(state: &State, now: u64, zone: &Z) -> Status
where
    Z::Offset: Display,
{
    let old = state.snapshot.is_some_and(|snapshot| now.saturating_sub(snapshot) > OLD);
    let unusable = match &state.problem {
        Some(Problem::Folder(problem)) => *problem != Folder::Busy,
        Some(_) => state.snapshot.is_none(),
        None => state.missing == Some(Missing::Server),
    };
    Status { line: line(state, old, |time| local(time, now, zone)), alert: old || unusable }
}

fn line(state: &State, old: bool, time: impl Fn(u64) -> String) -> String {
    if state.updating {
        return "Updating…".into();
    }
    match state.missing {
        Some(Missing::Folder) => return "Choose the game folder".into(),
        Some(Missing::Region) => return "Choose your region".into(),
        Some(Missing::Ruleset) => return "Choose your ruleset".into(),
        Some(Missing::Server) => return "The server address in the settings can't be used".into(),
        None => {}
    }
    let prices = match state.snapshot {
        Some(snapshot) => format!("{}prices from {}", if old { "old " } else { "" }, time(snapshot)),
        None => "no prices".into(),
    };
    match (&state.problem, state.missing_addon, state.updated) {
        (Some(Problem::Folder(problem)), _, _) => match problem {
            Folder::Gone => "The game folder isn't there".into(),
            Folder::NotTheGame => "Not the game's folder: choose _forever_".into(),
            Folder::Link(name) => format!("Can't write prices: {name} is a link to another folder"),
            Folder::Busy => "The game is reading the prices, trying again soon".into(),
            Folder::Write(reason) => format!("Can't write prices: {reason}"),
        },
        (Some(Problem::Server), _, _) => format!("Can't reach the price server · {prices}"),
        (Some(Problem::Refused(Refused::TooNew)), _, _) => format!("Please update importer-tray · {prices}"),
        (Some(Problem::Refused(Refused::Future)), _, _) => format!("Is this computer's clock right? · {prices}"),
        (Some(Problem::Refused(Refused::Bad(reason))), _, _) => format!("Unusable prices: {reason} · {prices}"),
        (None, Some(addon), _) => format!("{addon} isn't installed · {prices}"),
        (None, None, None) => "Updating…".into(), // the first update is about to start
        (None, None, Some(_)) if state.restart => "Restart the game once to load the prices".into(),
        (None, None, Some(updated)) if state.snapshot.is_none() => {
            format!("Updated {} · no prices for this ruleset yet", time(updated))
        }
        (None, None, Some(updated)) => format!("Updated {} · {prices}", time(updated)),
    }
}

/// The local time, with the date unless it is today.
fn local<Z: TimeZone>(time: u64, now: u64, zone: &Z) -> String
where
    Z::Offset: Display,
{
    let at = |time: u64| DateTime::from_timestamp(time as i64, 0).map(|utc| utc.with_timezone(zone));
    match (at(time), at(now)) {
        (Some(time), Some(now)) if time.date_naive() == now.date_naive() => time.format("%H:%M").to_string(),
        (Some(time), _) => time.format("%-d %b %H:%M").to_string(),
        (None, _) => "an unknown time".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::NOW; // noon UTC on 15 December 2026
    use chrono::FixedOffset;
    use std::io::ErrorKind;

    const HOUR: u64 = 3600;

    /// In a time zone one hour ahead.
    fn status(state: State) -> (String, bool) {
        let status = describe(&state, NOW, &FixedOffset::east_opt(3600).unwrap());
        (status.line, status.alert)
    }

    /// After an update at 12:50 local time that brought prices from 12:32.
    fn working() -> State {
        State { updated: Some(NOW - 600), snapshot: Some(NOW - 1680), ..State::default() }
    }

    #[test]
    fn every_state_has_its_line_and_icon() {
        let problem = |problem| State { problem: Some(problem), ..working() };
        let folder = |p| problem(Problem::Folder(p));
        let bad = |rule| problem(Problem::Refused(Refused::Bad(rule)));
        let missing = |missing| State { missing: Some(missing), ..State::default() };
        for (state, line, alert) in [
            (missing(Missing::Folder), "Choose the game folder", false),
            (missing(Missing::Region), "Choose your region", false),
            (missing(Missing::Ruleset), "Choose your ruleset", false),
            (missing(Missing::Server), "The server address in the settings can't be used", true),
            (State { updating: true, ..State::default() }, "Updating…", false),
            (State::default(), "Updating…", false),
            (working(), "Updated 12:50 · prices from 12:32", false),
            (
                State { missing_addon: Some("Auctionator"), ..working() },
                "Auctionator isn't installed · prices from 12:32",
                false,
            ),
            (State { restart: true, ..working() }, "Restart the game once to load the prices", false),
            (State { snapshot: None, ..working() }, "Updated 12:50 · no prices for this ruleset yet", false),
            (folder(Folder::Gone), "The game folder isn't there", true),
            (folder(Folder::NotTheGame), "Not the game's folder: choose _forever_", true),
            (folder(Folder::Link("AddOns")), "Can't write prices: AddOns is a link to another folder", true),
            (folder(Folder::Write(ErrorKind::PermissionDenied)), "Can't write prices: permission denied", true),
            (folder(Folder::Busy), "The game is reading the prices, trying again soon", false),
            (problem(Problem::Server), "Can't reach the price server · prices from 12:32", false),
            (problem(Problem::Refused(Refused::TooNew)), "Please update importer-tray · prices from 12:32", false),
            (problem(Problem::Refused(Refused::Future)), "Is this computer's clock right? · prices from 12:32", false),
            (bad("a file is damaged"), "Unusable prices: a file is damaged · prices from 12:32", false),
            (
                State { updated: None, snapshot: None, ..problem(Problem::Server) },
                "Can't reach the price server · no prices",
                true,
            ),
        ] {
            assert_eq!(status(state.clone()), (line.into(), alert), "{state:?}");
        }
    }

    #[test]
    fn old_prices_change_the_icon() {
        let aged = |age| State { snapshot: Some(NOW - age), ..working() };
        assert_eq!(status(aged(6 * HOUR)), ("Updated 12:50 · prices from 07:00".into(), false));
        assert_eq!(status(aged(6 * HOUR + 1)), ("Updated 12:50 · old prices from 06:59".into(), true));
        assert_eq!(status(aged(24 * HOUR)), ("Updated 12:50 · old prices from 14 Dec 13:00".into(), true));
        let offline = State { problem: Some(Problem::Server), ..aged(9 * HOUR) };
        assert_eq!(status(offline), ("Can't reach the price server · old prices from 04:00".into(), true));
        let updating = State { updating: true, ..aged(9 * HOUR) };
        assert_eq!(status(updating), ("Updating…".into(), true), "the icon must not flicker");
    }

    #[test]
    fn dates_are_local() {
        // 23:30 UTC the day before is already today one hour further east.
        let state = State { snapshot: Some(NOW - 12 * HOUR - 1800), ..working() };
        assert_eq!(status(state).0, "Updated 12:50 · old prices from 00:30");
    }
}
