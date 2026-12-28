//! AiDEX Setup: looks for a drive, checks a signed package, and installs it.

mod app;
mod commands;
mod error;
#[cfg(test)]
mod fixture;
mod install;
#[cfg(test)]
mod install_tests;
mod launch;
mod package;
mod target;

pub use app::run;
