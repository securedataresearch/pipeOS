//! pipe's daemon, for the resident alone (#440): the one connection it keeps
//! to pipe, over which private messages come and go.
//!
//! It is a WebSocket, and the daemon says who it is inside it, in its first
//! message, which ends in the token. The job's token is a word like its
//! others, so that message is read here and the key put where the word was.
//! Until it has come with the word nothing else is sent on: a job that is
//! not this one can connect to the port, and gets nowhere with it.
//!
//! What is sent on after that is all that pipe lets the box's name do there,
//! more than the boards that any other job is passed on to.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use super::{Keys, PIPE, PIPE_TOKEN, Search, broken, reach, refuse};
use crate::egress::{
    FromJob, LONGEST_HEAD, MOST_TUNNELS, Open, ParsedHead, Place, Shared, USED_UP, header_value, host_is_allowlisted,
};

/// How long the daemon has to say who it is.
const TO_SIGN_IN: Duration = Duration::from_secs(10);
/// How long one side is listened to before the other has its turn.
const TICK: Duration = Duration::from_millis(50);
/// The longest frame looked into: the sign-in is far shorter.
const LONGEST_FIRST: usize = 4096;

/// One frame as a client sends it: whole, masked and not long.
pub(super) struct Frame {
    pub(super) opcode: u8,
    mask: [u8; 4],
    /// Unmasked.
    pub(super) said: Vec<u8>,
    /// How much of what was read is this frame.
    pub(super) taken: usize,
}

/// The first frame in `from`: none while it has not all come; an error for
/// what is not looked into.
pub(super) fn frame(from: &[u8]) -> io::Result<Option<Frame>> {
    let [first, second, rest @ ..] = from else {
        return Ok(None);
    };
    // whole in one frame, none of the bits an extension would set, masked
    if first & 0xf0 != 0x80 || second & 0x80 == 0 {
        return Err(broken("not a frame that is read"));
    }
    let (length, rest, head) = match (second & 0x7f, rest) {
        (127, _) => return Err(broken("too long a frame")),
        (126, [a, b, rest @ ..]) => (usize::from(u16::from_be_bytes([*a, *b])), rest, 4),
        (126, _) => return Ok(None),
        (length, rest) => (usize::from(length), rest, 2),
    };
    if length > LONGEST_FIRST {
        return Err(broken("too long a frame"));
    }
    let [a, b, c, d, rest @ ..] = rest else {
        return Ok(None);
    };
    let mask = [*a, *b, *c, *d];
    let Some(said) = rest.get(..length) else {
        return Ok(None);
    };
    Ok(Some(Frame {
        opcode: first & 0x0f,
        mask,
        said: said.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m).collect(),
        taken: head + 4 + length,
    }))
}

/// A frame as a client sends it.
pub(super) fn framed(opcode: u8, mask: [u8; 4], said: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match u8::try_from(said.len()) {
        Ok(short) if short < 126 => out.push(0x80 | short),
        _ => {
            out.push(0x80 | 126);
            out.extend_from_slice(&u16::try_from(said.len()).unwrap_or(u16::MAX).to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    out.extend(said.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    out
}

/// The daemon's sign-in with `key` where `word` was, if `said` is one: a
/// message that is not compressed (its first byte is 0) and ends in the
/// word, with its length before it.
fn signed_with_the_key(said: &[u8], word: &str, key: &str) -> Option<Vec<u8>> {
    let length = u8::try_from(word.len()).ok().filter(|length| *length < 128)?;
    let before = said.strip_suffix(word.as_bytes())?.strip_suffix(&[length])?;
    if before.first() != Some(&0) || key.len() >= 1 << 14 {
        return None;
    }
    let mut out = before.to_vec();
    // a length as pipe's messages write one: seven bits a byte, low first
    let mut left = key.len();
    while left >= 128 {
        out.push(u8::try_from(left & 0x7f).ok()? | 0x80);
        left >>= 7;
    }
    out.push(u8::try_from(left).ok()?);
    out.extend_from_slice(key.as_bytes());
    Some(out)
}

/// What one side has said by now; none when it has ended.
fn heard(from: &mut impl Read, into: &mut [u8]) -> io::Result<Option<usize>> {
    match from.read(into) {
        Ok(0) => Ok(None),
        Ok(n) => Ok(Some(n)),
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Ok(Some(0)),
        Err(e) => Err(e),
    }
}

/// The lines of an answer's head, up to the empty one.
fn head_of(site: &mut impl Read) -> io::Result<String> {
    let mut head = Vec::new();
    let mut one = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= LONGEST_HEAD || site.read(&mut one)? == 0 {
            return Err(broken("not an answer"));
        }
        head.push(one[0]);
    }
    String::from_utf8(head).map_err(|_| broken("not text"))
}

/// Whether a request asks for the daemon's connection.
pub(super) fn is_asked(head: &ParsedHead, path: &str) -> bool {
    head.method == "GET"
        && path == "/ws"
        && header_value(&head.headers, "upgrade").is_some_and(|to| to.eq_ignore_ascii_case("websocket"))
}

/// Joins the daemon to pipe, and says who it is there with the box's key.
#[expect(clippy::too_many_lines, reason = "one connection, from its start to its end")]
pub(super) fn pass<S: FromJob>(
    job: &mut S,
    head: ParsedHead,
    keys: &Keys,
    shared: &Shared,
    open: &Open<'_>,
    asking: Place<'_>,
) {
    let Some(word) = keys.word(PIPE_TOKEN) else {
        return refuse(job, 401, "Unauthorized", "this run has no pipe key");
    };
    if !host_is_allowlisted(PIPE, &shared.policy) {
        shared.record_blocked(PIPE);
        return refuse(job, 403, "Forbidden", "site not on allowlist");
    }
    if !shared.take_bytes(0) {
        return refuse(job, 403, "Forbidden", USED_UP);
    }
    let Ok(secret) = std::fs::read_to_string(keys.vault.join(format!("key-{PIPE_TOKEN}"))) else {
        return refuse(job, 401, "Unauthorized", "the box holds this key no longer");
    };
    let mut site = match reach(PIPE, keys, shared, open) {
        Ok(site) => site,
        Err(why) => return refuse(job, 502, "Bad Gateway", &why),
    };
    let mut request = format!("GET /ws HTTP/1.1\r\nHost: {PIPE}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n");
    for name in ["sec-websocket-version", "sec-websocket-key", "user-agent"] {
        if let Some(value) = header_value(&head.headers, name) {
            request += &format!("{name}: {value}\r\n");
        }
    }
    request += "\r\n";
    let joined = (|| -> io::Result<()> {
        site.write_all(request.as_bytes())?;
        site.flush()?;
        let answer = head_of(&mut site)?;
        let mut lines = answer.lines();
        if lines.next().and_then(|first| first.split(' ').nth(1)) != Some("101") {
            return Err(broken("pipe did not take the connection"));
        }
        let accept = lines
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-accept"))
            .map(|(_, value)| value.trim())
            .ok_or_else(|| broken("not a WebSocket"))?;
        write!(
            job,
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        )?;
        job.flush()
    })();
    if joined.is_err() {
        return refuse(job, 502, "Bad Gateway", "pipe did not take the connection");
    }
    job.silent_for(super::SILENT);
    job.read_for(TICK);
    let _ = site.sock.set_read_timeout(Some(TICK));

    let by = Instant::now() + TO_SIGN_IN;
    let mut asking = Some(asking);
    let mut tunnel = None;
    let mut waiting = head.leftover;
    let mut search = Search::for_key(&secret);
    let (mut sent, mut received) = (request.len() as u64, 0);
    let mut some = vec![0; 16 * 1024];
    let _ = (|| -> io::Result<()> {
        loop {
            let Some(n) = heard(job, &mut some)? else {
                return Ok(());
            };
            waiting.extend_from_slice(&some[..n]);
            let mut on = Vec::new();
            while tunnel.is_none() {
                let Some(next) = frame(&waiting)? else { break };
                match next.opcode {
                    // a ping or a pong
                    9 | 10 => on.extend_from_slice(&waiting[..next.taken]),
                    2 => {
                        if let Some(said) = signed_with_the_key(&next.said, word, &secret) {
                            // it has the run's word: one of the run's own now
                            asking = None;
                            tunnel =
                                Some(Place::take(&shared.tunnels, MOST_TUNNELS).ok_or_else(|| broken("too many"))?);
                            on.extend(framed(2, next.mask, &said));
                        }
                        // anything else before that is left behind
                    }
                    _ => return Ok(()),
                }
                waiting.drain(..next.taken);
            }
            if tunnel.is_some() {
                on.append(&mut waiting);
            } else if Instant::now() >= by || waiting.len() > LONGEST_FIRST * 2 {
                return Ok(());
            }
            if !on.is_empty() {
                if !shared.take_bytes(on.len() as u64) {
                    return Ok(());
                }
                sent += on.len() as u64;
                site.write_all(&on)?;
                site.flush()?;
            }
            let Some(n) = heard(&mut site, &mut some)? else {
                return Ok(());
            };
            if n > 0 {
                let Some(back) = search.pass(&some[..n]) else {
                    shared.record_blocked(format!("{PIPE} (an answer with the key in it was stopped)"));
                    return Ok(());
                };
                if !shared.take_bytes(back.len() as u64) {
                    return Ok(());
                }
                received += back.len() as u64;
                job.write_all(&back)?;
                job.flush()?;
            }
        }
    })();
    drop((asking, tunnel));
    shared
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .record_allowed(PIPE, sent, received);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_is_given_the_key_where_its_word_was_and_nothing_else_is_a_sign_in() {
        let word = "w".repeat(64);
        // as the daemon of pipe 0.42.37 wrote it: not compressed, an
        // operation's number, the variant, the token with its length
        let mut said = vec![0, 1, 0xc8, 0x01, 2, 64];
        said.extend_from_slice(word.as_bytes());
        let signed = signed_with_the_key(&said, &word, "the-key").unwrap();
        assert_eq!(signed, [&[0, 1, 0xc8, 0x01, 2, 7][..], b"the-key"].concat());
        let long = "k".repeat(200);
        let signed = signed_with_the_key(&said, &word, &long).unwrap();
        assert_eq!(signed[5..7], [0xc8, 0x01]);
        assert_eq!(signed[7..], *long.as_bytes());
        // compressed, another word, or the word not at the end
        let mut compressed = said.clone();
        compressed[0] = 1;
        assert!(signed_with_the_key(&compressed, &word, "k").is_none());
        assert!(signed_with_the_key(&said, &"x".repeat(64), "k").is_none());
        said.push(0);
        assert!(signed_with_the_key(&said, &word, "k").is_none());
    }

    #[test]
    fn a_frame_is_read_when_it_is_all_there() {
        let whole = framed(2, [1, 2, 3, 4], &[9; 300]);
        assert!(frame(&whole[..whole.len() - 1]).unwrap().is_none());
        let read = frame(&whole).unwrap().unwrap();
        assert_eq!((read.opcode, read.taken, read.said), (2, whole.len(), vec![9; 300]));
        // not masked, or in parts
        assert!(frame(&[0x82, 0x01, 0]).is_err());
        assert!(frame(&[0x02, 0x81, 0, 0, 0, 0, 0]).is_err());
    }
}
