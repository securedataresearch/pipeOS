use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Instant;

use door::EgressPolicy;

use super::super::relay::{frame, framed};
use super::super::*;
use crate::egress::{RunningProxy, TestOptions};

fn pong(said: &[u8]) -> Vec<u8> {
    let mut out = vec![0x8a, u8::try_from(said.len()).unwrap()];
    out.extend_from_slice(said);
    out
}

/// pipe stands in: it takes a WebSocket, and hands on each frame it is sent
/// after the request.
fn pipe(dir: &Path) -> (u16, Receiver<String>, Receiver<Vec<u8>>) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let tls = Arc::new(crypto::tls::Browsers::new().unwrap());
    let authority = crypto::certificate::authority(PIPE, now).unwrap();
    let made = crypto::certificate::signed_by(&authority, PIPE, now).unwrap();
    tls.show(PIPE, made.certificate.as_bytes(), made.key.as_bytes())
        .unwrap();
    fs::write(dir.join("roots"), authority.certificate).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (asked, asks) = channel();
    let (heard, hears) = channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let timed = crypto::tls::Timed::new(stream, Instant::now() + Duration::from_secs(10));
            let mut stream = tls.accept(timed).unwrap();
            let mut got = Vec::new();
            let mut one = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap_or(0) == 1 {
                got.push(one[0]);
            }
            let _ = asked.send(String::from_utf8_lossy(&got).into_owned());
            let _ = stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n");
            let _ = stream.flush();
            let mut got = Vec::new();
            let mut part = [0; 4096];
            while let Ok(n @ 1..) = stream.read(&mut part) {
                got.extend_from_slice(&part[..n]);
                while let Ok(Some(next)) = frame(&got) {
                    // as pipe does: a pong says what its ping said
                    if next.opcode == 9 {
                        let _ = stream.write_all(&pong(&next.said));
                        let _ = stream.flush();
                    }
                    let _ = heard.send(next.said);
                    got.drain(..next.taken);
                }
            }
        }
    });
    (port, asks, hears)
}

#[test]
fn pipes_daemon_is_signed_in_with_the_key_and_pipe_hears_nothing_before_its_word() {
    let dir = std::env::temp_dir().join(format!("pipeosd-relay-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (port, asks, hears) = pipe(&dir);
    fs::write(dir.join("key-PIPE_RELAY_TOKEN"), "stand-in-key").unwrap();
    let start = |resident: bool| {
        let mut keys = Keys::new(dir.clone(), &[PIPE_TOKEN]).unwrap();
        if resident {
            keys.pass_the_relay();
        }
        let word = keys.word(PIPE_TOKEN).unwrap().to_string();
        let test = TestOptions {
            allow_loopback: true,
            host_overrides: BTreeMap::from([(PIPE.into(), IpAddr::V4(Ipv4Addr::LOCALHOST))]),
            roots: Some(dir.join("roots")),
            port: Some(port),
        };
        let policy = EgressPolicy {
            hosts: vec![PIPE.into()],
            ..EgressPolicy::default()
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        let proxy = RunningProxy::start(listener, policy, until, test, Some(keys)).unwrap();
        let mut stream = TcpStream::connect(at).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(
            stream,
            "GET /ws HTTP/1.1\r\nHost: {at}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nCookie: c=1\r\n\r\n"
        )
        .unwrap();
        let mut answer = Vec::new();
        let mut one = [0];
        while !answer.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
            answer.push(one[0]);
        }
        (proxy, stream, word, String::from_utf8(answer).unwrap())
    };
    let sign_in = |operation: u8, word: &str| {
        let mut said = vec![0, 1, 7, operation, u8::try_from(word.len()).unwrap()];
        said.extend_from_slice(word.as_bytes());
        framed(2, [5, 6, 7, 8], &said)
    };
    let ping = |said: &[u8]| framed(9, [1; 4], said);
    let ended = |stream: &mut TcpStream| {
        let mut rest = Vec::new();
        // closed with what was not read still there, or without
        let _ = stream.read_to_end(&mut rest);
        rest
    };

    // a job that is not the resident
    let (_proxy, _stream, _, answer) = start(false);
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");

    // the resident's port, asked by a job with no word, or with something
    // else than the sign-in first: nothing of pipe's, and pipe is not asked
    for first in [
        framed(2, [1; 4], b"\x00hello"),
        sign_in(2, &"0".repeat(64)),
        framed(1, [1; 4], b"text"),
    ] {
        let (_proxy, mut stream, word, _) = start(true);
        stream.write_all(&ping(b"stand-in-k")).unwrap();
        stream.write_all(&first).unwrap();
        stream.write_all(&sign_in(2, &word)).unwrap();
        assert_eq!(ended(&mut stream), b"");
    }
    // another operation that ends in the word
    let (_proxy, mut stream, word, _) = start(true);
    stream.write_all(&sign_in(7, &word)).unwrap();
    assert_eq!(ended(&mut stream), b"");
    assert!(asks.try_recv().is_err());

    let (proxy, mut stream, word, answer) = start(true);
    // RFC 6455's own example
    assert!(
        answer.starts_with("HTTP/1.1 101 ")
            && answer.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"),
        "{answer}"
    );
    stream.write_all(&ping(b"before")).unwrap();
    stream.write_all(&sign_in(2, &word)).unwrap();
    let asked = asks.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(
        asked.starts_with("GET /ws HTTP/1.1\r\nHost: pipe.online\r\n") && !asked.contains("Cookie"),
        "{asked}"
    );
    let next = || hears.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(next(), b"\x00\x01\x07\x02\x0cstand-in-key");
    // the guess that told box-4 the key, a letter at a time: each comes back
    // whole and at once, however much of it is right
    for guess in [&b"stand-in-ke"[..], b"stand-in-kX", b"s"] {
        stream.write_all(&ping(guess)).unwrap();
        assert_eq!(next(), guess);
        let mut back = vec![0; guess.len() + 2];
        stream.read_exact(&mut back).unwrap();
        assert_eq!(back, pong(guess));
    }
    // and all of it comes back not at all
    stream.write_all(&ping(b"stand-in-key")).unwrap();
    assert_eq!(ended(&mut stream), b"");
    let written = format!("{:?}", proxy.finish());
    assert!(
        written.contains("an answer with the key in it was stopped")
            && !written.contains(&word)
            && !written.contains("stand-in-key"),
        "{written}"
    );
    fs::remove_dir_all(&dir).unwrap();
}
