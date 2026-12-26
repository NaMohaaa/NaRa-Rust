//! Everything NaRa asks Windows and tells it. The rules are in `nara-core`; this crate only knows how to ask.

#![cfg(windows)]

pub mod discovery;
pub mod icons;
pub mod integration;
pub mod launching;
pub mod store;
pub mod system;
#[cfg(test)]
mod testing;
pub mod uninstalling;
pub mod updating;
pub mod watching;
