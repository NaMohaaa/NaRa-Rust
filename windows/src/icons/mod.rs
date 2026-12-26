//! One picture for each app, made when it is wanted and kept as a file.

mod compare;
mod composer;
mod decoder;
mod extractor;
mod frames;
mod gdi;
mod picture;
mod request;
mod service;
#[cfg(test)]
mod tests;

pub(crate) use request::APPS_FOLDER;
pub use service::{ICON_SIDE, IconService};
