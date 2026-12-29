//! What the service and its clients say to each other, and how.
//!
//! A message is four bytes of length (little endian) and JSON. Unknown fields,
//! unknown commands and oversized messages are errors.

pub mod client;
pub mod messages;
pub mod wire;

pub use client::Client;
pub use messages::*;

/// Raised when a message changes in a way that an older side would misread.
pub const PROTOCOL: u32 = 1;
pub const PIPE_NAME: &str = r"\\.\pipe\Sluice";
pub const SERVICE_NAME: &str = "Sluice";
