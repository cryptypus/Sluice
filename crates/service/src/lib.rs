//! The Sluice service: the only part that changes filters and the only one
//! that opens the database.

#[cfg(feature = "dev")]
mod demo;
pub mod inspect;
pub mod log;
pub mod observe;
pub mod run;
pub mod server;
mod speed;
pub mod state;
