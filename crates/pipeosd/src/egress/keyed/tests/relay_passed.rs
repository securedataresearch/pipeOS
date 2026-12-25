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
            let _ = stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: yes\r\n\r\n");
            let _ = stream.flush();
            let mut got = Vec::new();
            let mut part = [0; 4096];
            while let Ok(n @ 1..) = stream.read(&mut part) {
                got.extend_from_slice(&part[..n]);
                while let Ok(Some(next)) = frame(&got) {
                    let _ = heard.send(next.said);
                    got.drain(..next.taken);
                }
            }
        }
    });
    (port, asks, hears)
}

#[test]
fn pipes_daemon_is_signed_in_with_the_key_and_nothing_is_passed_on_before_its_word() {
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
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: a2V5\r\nCookie: c=1\r\n\r\n"
        )
        .unwrap();
        let mut first = [0; 12];
        stream.read_exact(&mut first).unwrap();
        (proxy, stream, word, first)
    };

    // a job that is not the resident
    let (_proxy, _stream, _, first) = start(false);
    assert_eq!(&first, b"HTTP/1.1 401");

    let (proxy, mut stream, word, first) = start(true);
    assert_eq!(&first, b"HTTP/1.1 101");
    let asked = asks.recv().unwrap();
    assert!(
        asked.starts_with("GET /ws HTTP/1.1\r\nHost: pipe.online\r\n") && !asked.contains("Cookie"),
        "{asked}"
    );
    let sign_in = |word: &str| {
        let mut said = vec![0, 1, 7, 2, u8::try_from(word.len()).unwrap()];
        said.extend_from_slice(word.as_bytes());
        framed(2, [5, 6, 7, 8], &said)
    };
    // neither another message nor another word is passed on
    stream.write_all(&framed(2, [1; 4], b"\x00hello")).unwrap();
    stream.write_all(&sign_in(&"0".repeat(64))).unwrap();
    stream.write_all(&sign_in(&word)).unwrap();
    stream.write_all(&framed(2, [1; 4], b"\x00after")).unwrap();
    let signed = hears.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(signed, b"\x00\x01\x07\x02\x0cstand-in-key");
    assert_eq!(hears.recv_timeout(Duration::from_secs(10)).unwrap(), b"\x00after");
    drop(stream);
    let written = format!("{:?}", proxy.finish());
    assert!(
        !written.contains(&word) && !written.contains("stand-in-key"),
        "{written}"
    );
    fs::remove_dir_all(&dir).unwrap();
}
