use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Instant;

use door::EgressPolicy;

use super::*;
use crate::egress::{RunningProxy, TestOptions};

fn goes(name: &str, via: Via, github: bool, method: &str, target: &str) -> bool {
    let (path, query) = target.split_once('?').map_or((target, None), |(p, q)| (p, Some(q)));
    route(name, via, github, method, path, query).is_some()
}

#[test]
fn only_the_listed_requests_are_passed_on_with_a_key() {
    let git = |method, target| goes(GH_TOKEN, Via::Port, true, method, target);
    assert!(git("GET", "/a/b.git/info/refs?service=git-upload-pack"));
    assert!(git("POST", "/a/b/git-receive-pack"));
    for (method, target) in [
        ("GET", "/a/b/info/refs"),
        ("GET", "/a/b/info/refs?service=git-upload-pack&x=1"),
        ("POST", "/../b/git-receive-pack"),
        ("POST", "/a/b/c/git-receive-pack"),
        ("GET", "/a/b/git-receive-pack"),
        ("GET", "/a/b"),
    ] {
        assert!(!git(method, target), "{method} {target}");
    }
    let claude = |method, target| goes(API_KEY, Via::Port, false, method, target);
    assert!(claude("POST", "/v1/messages?beta=true"));
    assert!(claude("POST", "/v1/messages/count_tokens"));
    assert!(!claude("GET", "/v1/messages"));
    assert!(!claude("POST", "/v1/files"));
    assert!(!claude("POST", "/v1/messages/../files"));
    let pipe = |method, target| goes(PIPE_TOKEN, Via::Port, false, method, target);
    assert!(pipe("GET", "/cohorts/api"));
    assert!(pipe("GET", "/cohorts/7/board.json"));
    assert!(pipe("GET", "/cohorts/7/board/thread/12"));
    assert!(pipe("POST", "/cohorts/7/board"));
    assert!(pipe("POST", "/cohorts/7/board/12/reply"));
    assert!(!pipe("GET", "/auth/key"));
    assert!(!pipe("DELETE", "/cohorts/7/board"));
    assert!(!pipe("GET", "/cohorts/x/board.json"));
    // a key is for its own tool's requests, and no other's
    assert!(!goes(PIPE_TOKEN, Via::Port, false, "POST", "/v1/messages"));
    assert!(!goes(GH_TOKEN, Via::Port, false, "GET", "/user"));
    assert!(!goes(API_KEY, Via::Socket, false, "GET", "/user"));
}

#[test]
fn github_is_refused_what_gives_a_lasting_way_in_or_keeps_secrets() {
    let gh = |method, target| goes(GH_TOKEN, Via::Socket, false, method, target);
    for target in [
        "/graphql",
        "/user",
        "/repos/a/b/pulls?state=open&head=a%3Ab",
        "/repos/a/hooks/pulls",
        "/repos/a/b/contents/keys",
        "/repos/a/b/git/refs/heads/x%20y",
    ] {
        assert!(gh("GET", target), "{target}");
    }
    assert!(!gh("DELETE", "/repos/a/b"));
    for target in [
        "/user/keys",
        "/User/Keys",
        "/user/%6beys",
        "/user/gpg_keys",
        "/user/ssh_signing_keys",
        "/applications/x/token",
        "/authorizations",
        "/repos/a/b/keys",
        "/repos/a/b/hooks/1",
        "/repos/a/b/actions/secrets/X",
        "/repos/a/b/dependabot/secrets",
        "/repos/a/b/environments/e/secrets",
        "/repositories/5/keys",
        "/orgs/a/hooks",
        "/orgs/a/actions/secrets",
        "/repos//b/keys",
        "/repos/a/b/keys/",
        "/repos/a/b/x/../keys",
        "/repos/a/b%2Fkeys",
        "/repos/a/b/%2e%2e/keys",
        "/repos/a/b\\keys",
        "/repos/a/b%5Ckeys",
        "/repos/a/b%00",
        "/repos/a/b%zz",
    ] {
        assert!(!gh("POST", target), "{target}");
    }
}

#[test]
fn a_body_whose_length_is_said_twice_or_oddly_is_not_taken() {
    let length = |headers: &[(&str, &str)]| {
        let headers: Vec<_> = headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        length_of(&headers)
    };
    assert_eq!(length(&[("Content-Length", "5")]), Some(Length::Of(5)));
    assert_eq!(length(&[("Transfer-Encoding", "Chunked")]), Some(Length::Chunked));
    assert_eq!(
        length(&[("content-length", "5"), ("transfer-encoding", "chunked")]),
        None
    );
    assert_eq!(length(&[("content-length", "+5")]), None);
    assert_eq!(length(&[("transfer-encoding", "gzip, chunked")]), None);
    let read = |text: &str| {
        let mut got = Vec::new();
        body(&mut text.as_bytes(), None, true, |part| {
            got.extend_from_slice(part);
            Ok(())
        })
        .map(|()| got)
    };
    assert_eq!(read("3\r\nabc\r\n0\r\n\r\n").unwrap(), b"abc");
    for bad in [
        "3\r\nabc\r\n0\r\nX: y\r\n\r\n",
        "3;x=y\r\nabc\r\n0\r\n\r\n",
        "3\r\nabcd\r\n0\r\n\r\n",
        "3\r\nab",
    ] {
        assert!(read(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_key_is_found_in_an_answer_also_in_two_parts_and_as_git_sends_it() {
    for found in ["stand-in-key".to_string(), as_git_sends("stand-in-key")] {
        let text = format!("before {found} after");
        for cut in 0..text.len() {
            let mut search = Search::for_key("stand-in-key");
            let (one, two) = text.as_bytes().split_at(cut);
            let first = search.pass(one);
            assert!(first.is_none() || search.pass(two).is_none(), "cut at {cut}");
        }
    }
    // what only begins like it is passed on, late at most
    let mut search = Search::for_key("stand-in-key");
    let mut out = search.pass(b"a stand-").unwrap();
    assert_eq!(out, b"a ");
    out.extend(search.pass(b"up comic").unwrap());
    assert_eq!(out, b"a stand-up comic");
}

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

    let back = ask("/graphql", &word);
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
        got.starts_with("POST /graphql HTTP/1.1\r\nHost: api.github.com\r\nAuthorization: token stand-in-key\r\n"),
        "{got}"
    );
    assert!(
        got.contains("Accept-Encoding: identity") && !got.contains("Cookie") && !got.contains(&word),
        "{got}"
    );

    assert!(ask("/graphql", &"0".repeat(64)).starts_with("HTTP/1.1 401"));
    assert!(ask("/user/keys", &word).starts_with("HTTP/1.1 403"));
    let moved = ask("/redirect", &word);
    assert!(
        moved.starts_with("HTTP/1.1 403") && moved.contains("redirect") && !moved.contains("elsewhere"),
        "{moved}"
    );
    let echoed = ask("/echo", &word);
    assert!(!echoed.contains("stand-in-key"), "{echoed}");

    fs::write(dir.join("key-GH_TOKEN"), "the-next-key").unwrap();
    let _ = hears.try_iter().count();
    assert!(ask("/graphql", &word).starts_with("HTTP/1.1 200"));
    assert!(hears.recv().unwrap().contains("Authorization: token the-next-key"));
    fs::remove_file(dir.join("key-GH_TOKEN")).unwrap();
    assert!(ask("/graphql", &word).starts_with("HTTP/1.1 401"));
    assert!(hears.try_recv().is_err());

    let summary = proxy.finish();
    let written = format!("{summary:?}");
    assert!(!written.contains(&word) && !written.contains("-key"), "{written}");
    assert!(written.contains("with the key in it"), "{written}");
    fs::remove_dir_all(&dir).unwrap();
}
