//! Reading and writing at the door: the socket, one line each way, and what can go wrong.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::{Request, Response};

/// Where `pipeosd` listens unless told otherwise.
pub const DEFAULT_SOCKET: &str = "/run/pipeos/door.sock";

/// The largest request or answer, in bytes, newline included. A longer line
/// is refused without being parsed.
pub const MAX_FRAME: usize = 256 * 1024;

/// How long either side waits for the other before giving up.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// What can go wrong when asking.
#[derive(Debug)]
pub enum DoorError {
    /// The socket could not be reached, or the connection broke.
    Io(io::Error),
    /// A line was longer than [`MAX_FRAME`].
    TooLong,
    /// The other side closed the connection without a full line.
    Closed,
    /// The line was not a request or an answer this build knows.
    Malformed(String),
}

impl std::fmt::Display for DoorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DoorError::Io(e) => write!(f, "{e}"),
            DoorError::TooLong => write!(f, "the message is longer than {MAX_FRAME} bytes"),
            DoorError::Closed => write!(f, "the connection closed before a full message arrived"),
            DoorError::Malformed(why) => write!(f, "not a message this version knows: {why}"),
        }
    }
}

impl std::error::Error for DoorError {}

impl From<io::Error> for DoorError {
    fn from(e: io::Error) -> Self {
        DoorError::Io(e)
    }
}

/// Reads one line of at most [`MAX_FRAME`] bytes, without its newline.
///
/// Never holds more than `MAX_FRAME` bytes, however much the other side
/// sends.
pub fn read_frame(stream: impl Read) -> Result<Vec<u8>, DoorError> {
    let mut line = Vec::new();
    let mut limited = BufReader::new(stream.take(MAX_FRAME as u64));
    limited.read_until(b'\n', &mut line)?;
    match line.pop() {
        Some(b'\n') => Ok(line),
        Some(_) if line.len() + 1 >= MAX_FRAME => Err(DoorError::TooLong),
        _ => Err(DoorError::Closed),
    }
}

/// Writes one message as a line of JSON.
pub fn write_frame(mut stream: impl Write, message: &impl Serialize) -> Result<(), DoorError> {
    let mut line = serde_json::to_vec(message).map_err(|e| DoorError::Malformed(e.to_string()))?;
    line.push(b'\n');
    if line.len() > MAX_FRAME {
        return Err(DoorError::TooLong);
    }
    stream.write_all(&line)?;
    stream.flush()?;
    Ok(())
}

/// Turns one line into a request, or says why it is not one.
pub fn parse_request(line: &[u8]) -> Result<Request, DoorError> {
    serde_json::from_slice(line).map_err(|e| DoorError::Malformed(e.to_string()))
}

/// Asks `pipeosd`, listening at `socket`, to carry out `request`.
pub fn ask(socket: &Path, request: &Request) -> Result<Response, DoorError> {
    ask_within(socket, request, TIMEOUT)
}

/// As [`ask`], waiting up to `wait` for the answer: for a request whose
/// answer takes time by design.
pub fn ask_within(socket: &Path, request: &Request, wait: Duration) -> Result<Response, DoorError> {
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    // `pipeosd` may refuse and close before it has read the request: then
    // the write can fail, and the refusal is still there to be read. The
    // answer is what the caller came for, so a failed write is reported only
    // when no answer arrived.
    let sent = write_frame(&stream, request);
    let line = match (read_frame(&stream), sent) {
        (Ok(line), _) => line,
        (Err(_), Err(not_sent)) => return Err(not_sent),
        (Err(no_answer), Ok(())) => return Err(no_answer),
    };
    serde_json::from_slice(&line).map_err(|e| DoorError::Malformed(e.to_string()))
}
