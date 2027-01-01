//! The local server behind the window: HTTP, JSON API and live events.

pub mod api;
pub mod events;
mod http;
mod system;

pub use http::serve;
