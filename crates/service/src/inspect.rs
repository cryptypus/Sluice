//! What a program's file says about itself. Slow, so it runs without the lock.

use sha2::{Digest, Sha256};
use sluice_core::{Millis, Signature, names};
use sluice_platform::{signature, system};
use std::io::Read;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspection {
    pub name: String,
    pub signature: Signature,
    pub sha256: String,
    pub size: u64,
    pub modified: Millis,
}

/// Size and time of the last change.
pub fn stamp(path: &str) -> Option<(u64, Millis)> {
    let m = std::fs::metadata(path).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as Millis);
    Some((m.len(), t))
}

pub fn inspect(path: &str) -> Option<Inspection> {
    let (size, modified) = stamp(path)?;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match file.read(&mut buf).ok()? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    let found = Inspection {
        name: system::description(path).unwrap_or_else(|| names::file_name(path).to_owned()),
        signature: signature::check(path),
        sha256: hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
        size,
        modified,
    };
    // Changed while we were reading: the parts would not belong together.
    (stamp(path) == Some((size, modified))).then_some(found)
}
