//! Rules, modes and the logic that turns them into filters.
//!
//! Nothing here touches Windows. The same compiled [`plan::Plan`] is given to
//! the kernel and to the rule simulator, so the two cannot disagree.

pub mod address;
pub mod check;
pub mod names;
pub mod plan;
pub mod types;

pub use address::{IpRange, Place, Places, PortRange, Ports};
pub use types::*;
