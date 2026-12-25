//! pipe's daemon, for the resident alone (#440): the one connection it keeps
//! to pipe, over which private messages come and go.
//!
//! It is a WebSocket, and the daemon says who it is inside it, in its first
//! message, which ends in the token. The job's token is a word like its
//! others. The box answers the daemon's request itself and reads that message;
//! only when it is the sign-in with the run's word does the box connect to
//! pipe and send it on, with the key where the word was. Before that nothing
//! reaches pipe: no connection and no ping. Another job can connect to the
//! port and is answered like the daemon, and no more: without the word
//! nothing is sent for it.
//!
//! What is sent on after that is all that pipe lets the box's name do there,
//! more than the boards that any other job is passed on to. What comes back
//! is looked through for the key a whole message at a time, so that nothing
//! the job receives tells how much of a guess was right. It is looked at as
//! it was sent: pipe can compress a message (its first byte is then 1), and a
//! key inside one would not be seen. pipe is sent the key to sign in and
//! sends it back in nothing.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use super::{Keys, PIPE, PIPE_TOKEN, broken, reach, refuse};
use crate::egress::{
    FromJob, LONGEST_HEAD, MOST_TUNNELS, Open, ParsedHead, Place, Shared, USED_UP, base64_encode, header_value,
    host_is_allowlisted,
};

/// How long the daemon has to say who it is.
const TO_SIGN_IN: Duration = Duration::from_secs(10);
/// How long one side is listened to before the other has its turn.
const TICK: Duration = Duration::from_millis(50);
/// The longest frame looked into from the job: the sign-in is far shorter.
const LONGEST_FIRST: usize = 4096;
/// The longest message held from pipe, with what frames it: pipe's own limit
/// for one is 1 MiB (`MAX_WS_FRAME_BYTES`).
const LONGEST_BACK: usize = (1 << 20) + 4096;
/// What a WebSocket's answer is made with, beside the asker's key (RFC 6455).
const ACCEPT_WITH: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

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

/// Adds a number as pipe's messages write one: seven bits a byte, low first.
fn number(out: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        out.push(u8::try_from(n & 0x7f).unwrap_or_default() | 0x80);
        n >>= 7;
    }
    out.push(u8::try_from(n).unwrap_or_default());
}

/// The daemon's sign-in with `key` where `word` was, if `said` is one and
/// nothing else.
///
/// The layout is pipe's, read in its source at v0.42.38. A message is one
/// byte, 0 for not compressed (`pipe-protocol/src/compress.rs`, `frame`),
/// then `ClientEnvelope` as postcard writes it
/// (`pipe-protocol/src/signaling/mod.rs`): `solicited`, 0 or 1 with a `u64`
/// of at most ten bytes, then the operation, which for `TokenIdentify` is 2:
/// the third of `ClientMsg` after `Ping` and `Hello`
/// (`pipe-protocol/src/signaling/client.rs`). Its one field is the token,
/// with its length before it. A word is never shorter compressed, so the
/// daemon sends its sign-in as it is.
fn signed_with_the_key(said: &[u8], word: &str, key: &str) -> Option<Vec<u8>> {
    let rest = match said.strip_prefix(&[0])? {
        [0, rest @ ..] => rest,
        [1, rest @ ..] => {
            let last = rest.iter().take(10).position(|b| *b < 0x80)?;
            &rest[last + 1..]
        }
        _ => return None,
    };
    let mut wanted = vec![2];
    number(&mut wanted, word.len());
    wanted.extend_from_slice(word.as_bytes());
    // in the same time whatever is wrong with it: another job on the box can
    // connect here, and is to learn nothing of the run's word from how long
    // a no takes
    if !crypto::same_bytes(rest, &wanted) {
        return None;
    }
    let mut out = said[..said.len() - wanted.len() + 1].to_vec();
    number(&mut out, key.len());
    out.extend_from_slice(key.as_bytes());
    Some(out)
}

/// Waits for the sign-in: the frame to send pipe for it, and what the job
/// had sent after it. None when anything else comes first, or nothing in
/// time. A ping or a pong is left behind.
fn sign_in(job: &mut impl Read, mut waiting: Vec<u8>, word: &str, key: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let by = Instant::now() + TO_SIGN_IN;
    let mut some = [0; 4096];
    while Instant::now() < by {
        while let Some(next) = frame(&waiting).ok()? {
            waiting.drain(..next.taken);
            match next.opcode {
                9 | 10 => {}
                2 => {
                    let said = signed_with_the_key(&next.said, word, key)?;
                    return Some((framed(2, next.mask, &said), waiting));
                }
                _ => return None,
            }
        }
        let n = heard(job, &mut some).ok()??;
        waiting.extend_from_slice(&some[..n]);
    }
    None
}

/// Why nothing more of pipe's is passed on.
#[derive(Debug, PartialEq, Eq)]
enum Stop {
    /// The key is in it.
    Key,
    /// Too long, or not as a server writes a WebSocket.
    Unread,
}

/// What pipe sends, passed on a whole message at a time.
struct Messages {
    key: Vec<u8>,
    /// What has come of the frame that is not all here.
    waiting: Vec<u8>,
    /// The frames of a message that is not all here, as they came.
    frames: Vec<u8>,
    /// What those frames say.
    said: Vec<u8>,
}

impl Messages {
    fn looked_for(key: &str) -> Self {
        Self {
            key: key.as_bytes().to_vec(),
            waiting: Vec::new(),
            frames: Vec::new(),
            said: Vec::new(),
        }
    }

    /// Every place is compared, each in constant time, so that how long it
    /// takes says nothing of how near a guess was.
    fn holds_the_key(&self, said: &[u8]) -> bool {
        said.windows(self.key.len())
            .fold(false, |found, part| found | crypto::same_bytes(part, &self.key))
    }

    /// Takes what came and gives what may be passed on.
    fn pass(&mut self, data: &[u8]) -> Result<Vec<u8>, Stop> {
        self.waiting.extend_from_slice(data);
        let mut out = Vec::new();
        let mut at = 0;
        while let [first, second, rest @ ..] = &self.waiting[at..] {
            // no extension was asked for, and a server masks nothing
            if first & 0x70 != 0 || second & 0x80 != 0 {
                return Err(Stop::Unread);
            }
            let (length, head) = match (second, rest) {
                (126, [a, b, ..]) => (u64::from(u16::from_be_bytes([*a, *b])), 4),
                (127, [a, b, c, d, e, f, g, h, ..]) => (u64::from_be_bytes([*a, *b, *c, *d, *e, *f, *g, *h]), 10),
                (126 | 127, _) => break,
                (length, _) => (u64::from(*length), 2),
            };
            let (fin, opcode) = (first & 0x80 != 0, first & 0x0f);
            let length = usize::try_from(length)
                .ok()
                .filter(|length| *length <= LONGEST_BACK)
                .ok_or(Stop::Unread)?;
            let Some(whole) = self.waiting.get(at..at + head + length) else {
                break;
            };
            match opcode {
                // a close, a ping or a pong, which may come between the
                // parts of a message
                8..=10 if fin && length <= 125 => {
                    if self.holds_the_key(&whole[head..]) {
                        return Err(Stop::Key);
                    }
                    out.extend_from_slice(whole);
                }
                // a message, or the next part of the one begun
                0..=2 if (opcode == 0) != self.frames.is_empty() => {
                    if self.frames.len() + whole.len() > LONGEST_BACK {
                        return Err(Stop::Unread);
                    }
                    self.frames.extend_from_slice(whole);
                    self.said.extend_from_slice(&whole[head..]);
                    if fin {
                        if self.holds_the_key(&self.said) {
                            return Err(Stop::Key);
                        }
                        out.append(&mut self.frames);
                        self.said.clear();
                    }
                }
                _ => return Err(Stop::Unread),
            }
            at += head + length;
        }
        self.waiting.drain(..at);
        Ok(out)
    }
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

/// Asks pipe for the daemon's WebSocket, with what the daemon said of
/// itself. None of pipe's answer is passed on.
fn ask(site: &mut (impl Read + Write), headers: &[(String, String)]) -> io::Result<usize> {
    let mut request = format!("GET /ws HTTP/1.1\r\nHost: {PIPE}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n");
    for name in ["sec-websocket-version", "sec-websocket-key", "user-agent"] {
        if let Some(value) = header_value(headers, name) {
            request += &format!("{name}: {value}\r\n");
        }
    }
    request += "\r\n";
    site.write_all(request.as_bytes())?;
    site.flush()?;
    if head_of(site)?.split(' ').nth(1) != Some("101") {
        return Err(broken("pipe did not take the connection"));
    }
    Ok(request.len())
}

/// Answers the daemon, and when it has signed in joins it to pipe, saying
/// who it is there with the box's key.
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
    let secret = std::fs::read_to_string(keys.vault.join(format!("key-{PIPE_TOKEN}")));
    let Some(secret) = secret.ok().filter(|secret| !secret.is_empty()) else {
        return refuse(job, 401, "Unauthorized", "the box holds this key no longer");
    };
    let Some(asked) = header_value(&head.headers, "sec-websocket-key") else {
        return refuse(job, 400, "Bad Request", "not a WebSocket");
    };
    let accept = base64_encode(&crypto::sha1_for_websocket(format!("{asked}{ACCEPT_WITH}").as_bytes()));
    let answered = write!(
        job,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    )
    .and_then(|()| job.flush());
    if answered.is_err() {
        return;
    }
    job.silent_for(super::SILENT);
    job.read_for(TICK);
    let Some((mut on, after)) = sign_in(job, head.leftover, word, &secret) else {
        return;
    };
    // it has the run's word: one of the run's own now
    drop(asking);
    let Some(_tunnel) = Place::take(&shared.tunnels, MOST_TUNNELS) else {
        return;
    };
    let Ok(mut site) = reach(PIPE, keys, shared, open) else {
        return;
    };
    let Ok(request) = ask(&mut site, &head.headers) else {
        return;
    };
    let _ = site.sock.set_read_timeout(Some(TICK));

    on.extend(after);
    let mut messages = Messages::looked_for(&secret);
    let (mut sent, mut received) = (request as u64, 0);
    let mut some = vec![0; 16 * 1024];
    let _ = (|| -> io::Result<()> {
        loop {
            if !on.is_empty() {
                if !shared.take_bytes(on.len() as u64) {
                    return Ok(());
                }
                sent += on.len() as u64;
                site.write_all(&on)?;
                site.flush()?;
                on.clear();
            }
            let Some(n) = heard(&mut site, &mut some)? else {
                return Ok(());
            };
            if n > 0 {
                let back = match messages.pass(&some[..n]) {
                    Ok(back) => back,
                    Err(why) => {
                        if why == Stop::Key {
                            shared.record_blocked(format!("{PIPE} (an answer with the key in it was stopped)"));
                        }
                        return Ok(());
                    }
                };
                if !shared.take_bytes(back.len() as u64) {
                    return Ok(());
                }
                received += back.len() as u64;
                job.write_all(&back)?;
                job.flush()?;
            }
            let Some(n) = heard(job, &mut some)? else {
                return Ok(());
            };
            on.extend_from_slice(&some[..n]);
        }
    })();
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
        // not compressed, asked for under a number, the operation, the token
        // with its length
        let said = |before: &[u8]| [before, &[64], word.as_bytes()].concat();
        let signed = signed_with_the_key(&said(&[0, 1, 0xc8, 0x01, 2]), &word, "the-key").unwrap();
        assert_eq!(signed, [&[0, 1, 0xc8, 0x01, 2, 7][..], b"the-key"].concat());
        let long = "k".repeat(200);
        let signed = signed_with_the_key(&said(&[0, 0, 2]), &word, &long).unwrap();
        assert_eq!(signed[..5], [0, 0, 2, 0xc8, 0x01]);
        assert_eq!(signed[5..], *long.as_bytes());
        // compressed, another operation, something before the operation, a
        // number with no end
        for before in [
            &[1, 0, 2][..],
            &[0, 0, 7],
            &[0, 1, 7, 3, 2],
            &[0, 5, 2],
            &[0, 1, 0x80, 2],
        ] {
            assert!(signed_with_the_key(&said(before), &word, "k").is_none(), "{before:?}");
        }
        assert!(signed_with_the_key(&said(&[0, 0, 2]), &"x".repeat(64), "k").is_none());
        assert!(signed_with_the_key(&[said(&[0, 0, 2]), vec![0]].concat(), &word, "k").is_none());
    }

    /// What the real pipe sends to sign in, so that a pipe that writes it
    /// otherwise is seen here and not on a box, where the daemon would only
    /// never sign in. Recorded from pipe 0.42.38 (the release's
    /// `pipe-linux-x86_64-gnu`), started as `pipe run` with a home of its
    /// own, `PIPE_SERVER=ws://127.0.0.1:PORT`, `PIPE_INSECURE_TRANSPORT=1`
    /// and `PIPE_RELAY_TOKEN` 64 times the letter a, against a listener that
    /// answered 101 and wrote down the first frame (2026-12-25). For a later
    /// pipe: record again, and put what it sent here.
    #[test]
    fn the_sign_in_of_the_real_pipe_is_read() {
        const SAID: [u8; 14] = [
            0x00, 0x01, 0xfe, 0xc3, 0x80, 0xff, 0x8e, 0xf9, 0x93, 0xa3, 0xb2, 0x01, 0x02, 0x40,
        ];
        let word = "a".repeat(64);
        let recorded = [&SAID[..], word.as_bytes()].concat();
        let read = frame(&framed(2, [7, 8, 9, 10], &recorded)).unwrap().unwrap();
        let signed = signed_with_the_key(&read.said, &word, "the-key").unwrap();
        assert_eq!(signed, [&SAID[..13], &[7], b"the-key"].concat());
    }

    /// A frame as a server sends it.
    fn from_pipe(first: u8, said: &[u8]) -> Vec<u8> {
        let mut out = vec![first, u8::try_from(said.len()).unwrap()];
        out.extend_from_slice(said);
        out
    }

    #[test]
    fn what_pipe_sends_is_passed_on_a_whole_message_at_a_time() {
        let mut messages = Messages::looked_for("the-key");
        // a beginning of the key is not held back, as a message or a pong
        let near = [from_pipe(0x82, b"\0the-ke"), from_pipe(0x8a, b"the-ke")].concat();
        assert_eq!(messages.pass(&near).unwrap(), near);
        // a message in parts is passed on when its last has come
        let first = from_pipe(0x02, b"one");
        let ping = from_pipe(0x89, b"");
        let last = from_pipe(0x80, b"two");
        assert_eq!(messages.pass(&first).unwrap(), b"");
        assert_eq!(messages.pass(&ping).unwrap(), ping);
        assert_eq!(messages.pass(&last[..3]).unwrap(), b"");
        assert_eq!(messages.pass(&last[3..]).unwrap(), [first, last].concat());
        // the key, over two parts or in a pong
        assert_eq!(messages.pass(&from_pipe(0x02, b"the-")).unwrap(), b"");
        assert_eq!(messages.pass(&from_pipe(0x80, b"key")), Err(Stop::Key));
        let pong = from_pipe(0x8a, b"is the-key");
        assert_eq!(Messages::looked_for("the-key").pass(&pong), Err(Stop::Key));
        // one too long is not waited for
        let mut long = vec![0x82, 127];
        long.extend_from_slice(&(2u64 << 20).to_be_bytes());
        assert_eq!(Messages::looked_for("the-key").pass(&long), Err(Stop::Unread));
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
