use crate::messages::{Envelope, Failure, FailureKind};
use crate::PROTOCOL;
use sluice_platform::pipe::Pipe;
use sluice_platform::{Error, Result};
use std::time::Duration;

/// Requests are small; the largest is an imported list of addresses.
pub const MAX_REQUEST: usize = 4 * 1024 * 1024;
/// 10,000 programs fit easily.
pub const MAX_RESPONSE: usize = 32 * 1024 * 1024;
/// Once a message has begun, the rest must follow within this time.
const MESSAGE_TIME: Duration = Duration::from_secs(5);

/// Reads one message. None if the other side left between messages.
pub fn read(pipe: &Pipe, max: usize, wait: Option<Duration>) -> Result<Option<Vec<u8>>> {
    let mut head = [0u8; 4];
    let n = pipe.read(&mut head, wait)?;
    if n == 0 {
        return Ok(None);
    }
    pipe.read_exact(&mut head[n..], MESSAGE_TIME)?;
    let len = u32::from_le_bytes(head) as usize;
    if len == 0 || len > max {
        return Err(Error::new(format!("A message of {len} bytes is not allowed"), 13));
    }
    // Grow with what really arrives, not with what was announced.
    let mut body = Vec::new();
    while body.len() < len {
        let start = body.len();
        body.resize(len.min(start + 64 * 1024), 0);
        pipe.read_exact(&mut body[start..], MESSAGE_TIME)?;
    }
    Ok(Some(body))
}

pub fn write(pipe: &Pipe, body: &[u8]) -> Result<()> {
    let mut message = Vec::with_capacity(body.len() + 4);
    message.extend((body.len() as u32).to_le_bytes());
    message.extend(body);
    pipe.write_all(&message, MESSAGE_TIME)
}

/// Turns bytes from an untrusted client into a request. An error comes with the
/// id of the message, or 0 if that could not be read either.
pub fn decode_request(body: &[u8]) -> std::result::Result<Envelope, (u64, Failure)> {
    let refuse = |id, kind, message: String| (id, Failure { kind, message });
    // Look at the version first: a newer client may send fields we do not know.
    #[derive(serde::Deserialize)]
    struct Head {
        v: u32,
        #[serde(default)]
        id: u64,
    }
    match serde_json::from_slice::<Head>(body) {
        Ok(h) if h.v != PROTOCOL => {
            let message = format!("The app speaks version {} and the service version {PROTOCOL}. Install the same version of both.", h.v);
            Err(refuse(h.id, FailureKind::Version, message))
        }
        Err(e) => Err(refuse(0, FailureKind::Invalid, format!("The message could not be read: {e}"))),
        Ok(h) => serde_json::from_slice(body)
            .map_err(|e| refuse(h.id, FailureKind::Invalid, format!("The message could not be read: {e}"))),
    }
}
