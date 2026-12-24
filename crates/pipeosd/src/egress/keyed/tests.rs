use super::*;

mod run;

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
