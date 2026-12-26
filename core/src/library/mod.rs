//! What the user decided about their apps: favourites, collections, categories, names and orders.

pub mod query;
pub(crate) mod reconcile;
pub(crate) mod rules;
mod service;

pub use service::LibraryService;
