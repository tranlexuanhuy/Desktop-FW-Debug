//! Embedded Linux boards. Everything goes through the system `ssh` with key login.

mod config;
mod plan;
mod probe;
mod recipe;
mod source;
mod ssh;
#[cfg(test)]
mod tests;

pub use config::{info, load, save, Config};
pub use plan::{plan, Stage};
pub use probe::probe;
pub use source::clone;
pub use ssh::{init, install_key_argv, pull, push, ssh_argv};
