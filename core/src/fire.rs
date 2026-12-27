//! The fire of NaRa. The pages draw theirs with the same rules in `app/ui/js/fire.js`.

mod film;
mod mood;
mod painter;

pub use film::{Film, NoFilm};
pub use mood::Mood;
pub use painter::Painter;

/// The strength at which the fire looks as in the icon. 0 is calm, 1 is wild.
pub const NORMAL: f64 = 0.5;
