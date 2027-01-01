//! A pet that floats over your other windows and shows what your Claude chats
//! are doing.
#![windows_subsystem = "windows"]

mod card;
mod chats;
mod film;
mod install;
mod pet;
mod win;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("start") => install::start(),
        _ => pet::run(),
    }
}
