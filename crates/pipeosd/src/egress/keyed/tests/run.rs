use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Instant;

use door::EgressPolicy;

use super::super::*;
use crate::egress::{RunningProxy, TestOptions};

/// A stand-in for every site, with a certificate of its own authority. What
/// it is sent goes to the channel; what it answers is said by the path.
fn site(dir: &Path) -> (u16, Receiver<String>) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let tls = Arc::new(crypto::tls::Browsers::new().unwrap());
    let mut roots = String::new();
    // one certificate is shown to whoever asks for its name
    for name in [GITHUB_API, ANTHROPIC, GITHUB_GIT, PIPE] {
        let authority = crypto::certificate::authority(name, now).unwrap();
        let made = crypto::certificate::signed_by(&authority, name, now).unwrap();
        tls.show(name, made.certificate.as_bytes(), made.key.as_bytes())
            .unwrap();
        roots += &authority.certificate;
    }
    fs::write(dir.join("roots"), roots).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (heard, hears) = channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let timed = crypto::tls::Timed::new(stream, Instant::now() + Duration::from_secs(10));
            let mut stream = tls.accept(timed).unwrap();
            let mut got = Vec::new();
            let mut part = [0; 4096];
            loop {
                let n = stream.read(&mut part).unwrap_or(0);
                got.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&got);
                let chunked = text.contains("transfer-encoding: chunked");
                if n == 0 || (text.contains("\r\n\r\n") && (!chunked || text.ends_with("0\r\n\r\n"))) {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&got).into_owned();
            let answer = if text.contains("/redirect") {
                "HTTP/1.1 302 Found\r\nLocation: https://elsewhere.example/\r\nContent-Length: 0\r\n\r\n".into()
            } else if text.contains("/echo") {
                let sent = text
                    .lines()
                    .find(|line| line.starts_with("Authorization"))
                    .unwrap_or("");
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{sent}", sent.len())
            } else {
                "HTTP/1.1 200 OK\r\nSet-Cookie: a=b\r\nLocation: /x\r\nContent-Type: text/plain\r\n\
                 Transfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n3\r\nllo\r\n0\r\n\r\n"
                    .into()
            };
            let _ = heard.send(text);
            let _ = stream.write_all(answer.as_bytes());
            let _ = stream.flush();
            stream.conn.send_close_notify();
            let _ = stream.flush();
        }
    });
    (port, hears)
}

#[test]
fn a_run_uses_a_key_it_never_holds_until_the_key_is_forgotten() {
    let dir = std::env::temp_dir().join(format!("pipeosd-keyed-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (port, hears) = site(&dir);
    fs::write(dir.join("key-GH_TOKEN"), "stand-in-key").unwrap();
    let mut keys = Keys::new(dir.clone(), &[GH_TOKEN]).unwrap();
    let word = keys.word(GH_TOKEN).unwrap().to_string();
    assert_eq!(word.len(), 64);
    let at = dir.join("sock");
    let socket = UnixListener::bind(&at).unwrap();
    socket.set_nonblocking(true).unwrap();
    keys.socket = Some(socket);
    let test = TestOptions {
        allow_loopback: true,
        host_overrides: BTreeMap::from([(GITHUB_API.into(), IpAddr::V4(Ipv4Addr::LOCALHOST))]),
        roots: Some(dir.join("roots")),
        port: Some(port),
    };
    let policy = EgressPolicy {
        hosts: vec![GITHUB_API.into()],
        ..EgressPolicy::default()
    };
    let until = Instant::now() + Duration::from_secs(20);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = RunningProxy::start(listener, policy, until, test, Some(keys)).unwrap();
    for (name, value) in proxy.env_vars() {
        assert!(!value.contains("stand-in-key"), "{name}");
    }
    let ask = |path: &str, word: &str| {
        let mut stream = std::os::unix::net::UnixStream::connect(&at).unwrap();
        write!(
            stream,
            "POST {path} HTTP/1.1\r\nHost: api.github.com\r\nAuthorization: token {word}\r\n\
             Cookie: c=1\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n"
        )
        .unwrap();
        let mut back = String::new();
        let _ = stream.read_to_string(&mut back);
        back
    };

    let back = ask("/repos/o/r/pulls", &word);
    assert!(back.starts_with("HTTP/1.1 200"), "{back}");
    // in whatever parts it comes to the job, it is all of it
    let mut got = Vec::new();
    let chunks = back.split_once("\r\n\r\n").unwrap().1;
    body(&mut chunks.as_bytes(), None, true, |part| {
        got.extend_from_slice(part);
        Ok(())
    })
    .unwrap();
    assert_eq!(got, b"hello");
    assert!(
        !back.contains("Cookie") && !back.to_lowercase().contains("location"),
        "{back}"
    );
    let got = hears.recv().unwrap();
    assert!(
        got.starts_with(
            "POST /repos/o/r/pulls HTTP/1.1\r\nHost: api.github.com\r\nAuthorization: token stand-in-key\r\n"
        ),
        "{got}"
    );
    assert!(
        got.contains("Accept-Encoding: identity") && !got.contains("Cookie") && !got.contains(&word),
        "{got}"
    );

    assert!(ask("/repos/o/r/pulls", &"0".repeat(64)).starts_with("HTTP/1.1 401"));
    // refused in words that say which it was
    let refused = ask("/graphql", &word);
    assert!(
        refused.starts_with("HTTP/1.1 403") && refused.contains("POST /graphql\"}"),
        "{refused}"
    );
    // a named request with something after its `?` that is not: said so
    let followed = ask("/repos/o/r/pulls?head=x", &word);
    assert!(
        followed.contains("POST /repos/o/r/pulls asked with ?head=x\"}"),
        "{followed}"
    );
    // of a long one, the end is kept
    let long = ask(
        &format!("/repos/o/{}/actions/runners/registration-token", "r".repeat(150)),
        &word,
    );
    assert!(long.contains("POST /repos/o/rrr") && long.contains("...rr"), "{long}");
    assert!(long.contains("/actions/runners/registration-token\"}"), "{long}");
    // its own word with another character in its middle is not whole again
    // in what it is told, nor in the run's record
    let (first, second) = word.split_at(32);
    let split = ask(&format!("/n/{first}\u{e9}{second}"), &word);
    assert!(
        split.contains("GET /n/[a word]") || split.contains("POST /n/[a word]"),
        "{split}"
    );
    assert!(!split.contains(&word), "{split}");
    let moved = ask("/repos/o/redirect/pulls", &word);
    assert!(
        moved.starts_with("HTTP/1.1 403") && moved.contains("redirect") && !moved.contains("elsewhere"),
        "{moved}"
    );
    let echoed = ask("/repos/o/echo/pulls", &word);
    assert!(!echoed.contains("stand-in-key"), "{echoed}");

    fs::write(dir.join("key-GH_TOKEN"), "the-next-key").unwrap();
    let _ = hears.try_iter().count();
    assert!(ask("/repos/o/r/pulls", &word).starts_with("HTTP/1.1 200"));
    assert!(hears.recv().unwrap().contains("Authorization: token the-next-key"));
    fs::remove_file(dir.join("key-GH_TOKEN")).unwrap();
    assert!(ask("/repos/o/r/pulls", &word).starts_with("HTTP/1.1 401"));
    assert!(hears.try_recv().is_err());

    let summary = proxy.finish();
    let written = format!("{summary:?}");
    assert!(!written.contains(&word) && !written.contains("-key"), "{written}");
    assert!(written.contains("with the key in it"), "{written}");
    assert!(
        written.contains("api.github.com (not passed on: POST /graphql)"),
        "{written}"
    );
    // the record has the end of a long request, and what one was asked with
    assert!(written.contains("/actions/runners/registration-token)"), "{written}");
    assert!(written.contains("asked with ?head=x)"), "{written}");
    fs::remove_dir_all(&dir).unwrap();
}
