// SPDX-License-Identifier: GPL-3.0-or-later
//! Downloads the published prices and writes them into the game's `Importator_Data` addon.

pub mod autostart;
pub mod check;
pub mod data;
#[cfg(test)]
mod fake;
pub mod folder;
pub mod icon;
pub mod menu;
pub mod picker;
pub mod schedule;
pub mod settings;
pub mod status;
pub mod update;
pub mod worker;
