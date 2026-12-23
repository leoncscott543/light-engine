//! Light's shared launcher and laboratory presentation.

mod action;
mod app;
mod avatars;
pub mod build_status;
mod colormap;
mod explorer;
mod fmt;
mod hit;
mod input;
mod inspection;
mod launch;
pub mod reload;
mod theme;
mod views;
#[cfg(test)]
mod visual_review;
mod widgets;

#[cfg(any(feature = "embedded", target_os = "ios"))]
pub mod embedded;

/// Integration seam used by the desktop command-line host.
#[cfg(not(target_os = "ios"))]
#[doc(hidden)]
pub mod desktop {
    pub use crate::action::{Action, DataSection, DataSource};
    pub use crate::app::{App, RunState, Tab};
    pub use crate::hit::HitMap;
    pub use crate::input::map_terminal_event;
    pub use crate::launch::run as run_launcher;
    pub use crate::theme::Theme;
    pub use crate::views::render;
}
