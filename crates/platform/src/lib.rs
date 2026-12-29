//! Every call into Windows, behind safe functions.
//!
//! This is the only crate in the workspace that may contain `unsafe`. Each
//! block says why it is sound.

#![cfg(windows)]

pub mod connections;
pub mod elevate;
mod error;
mod handle;
pub mod icon;
pub mod paths;
pub mod pipe;
pub mod process;
pub mod programs;
pub mod signature;
pub mod system;
pub mod traffic;
pub mod wfp;

pub use error::{Error, Result};
