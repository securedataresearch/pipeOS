use super::*;

mod relay_passed;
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
fn of_githubs_api_only_four_things_with_a_pull_request_and_the_reading_of_issues_are_passed_on() {
    let gh = |method, target| goes(GH_TOKEN, Via::Socket, false, method, target);
    assert!(gh("GET", "/repos/a/b/pulls?head=a%3Apiece-1&state=all"));
    assert!(gh("POST", "/repos/a/b/pulls"));
    assert!(gh("GET", "/repos/a/b/pulls/12"));
    assert!(gh("PUT", "/repos/a/b/pulls/12/merge"));
    assert!(gh("GET", "/repos/a/b/issues"));
    assert!(gh(
        "GET",
        "/repos/a/b/issues?state=open&labels=epic&per_page=100&page=2"
    ));
    assert!(gh("GET", "/repos/a/b/issues/440"));
    for (method, target) in [
        // what a list of refusals let through
        ("PUT", "/user/codespaces/secrets/X"),
        ("POST", "/user/emails"),
        ("POST", "/repos/a/b/actions/runners/registration-token"),
        ("PUT", "/repos/a/b/collaborators/x"),
        ("POST", "/repos/a/b/transfer"),
        ("POST", "/orgs/a/private-registries"),
        ("POST", "/graphql"),
        // and what is beside the four
        ("GET", "/user"),
        ("GET", "/repos/a/b"),
        ("PATCH", "/repos/a/b/pulls/12"),
        ("POST", "/repos/a/b/pulls/12"),
        ("PUT", "/repos/a/b/pulls"),
        ("DELETE", "/repos/a/b/pulls/12/merge"),
        ("GET", "/repos/a/b/pulls?per_page=1"),
        ("POST", "/repos/a/b/pulls?head=x"),
        ("GET", "/repos/a/b/pulls/x"),
        ("GET", "/repos/a/b/pulls/12/files"),
        ("GET", "/repos/a/b/pulls/"),
        ("GET", "/repos/../b/pulls"),
        ("GET", "/repos/a%2Fx/b/pulls"),
        ("GET", "/repos/a/b/pulls/../keys"),
        // an issue is read, and nothing else
        ("POST", "/repos/a/b/issues"),
        ("PATCH", "/repos/a/b/issues/440"),
        ("GET", "/repos/a/b/issues/440/comments"),
        ("POST", "/repos/a/b/issues/440/comments"),
        ("PUT", "/repos/a/b/issues/440/lock"),
        ("GET", "/repos/a/b/issues/440?x=1"),
        ("GET", "/repos/a/b/issues?creator=x"),
        ("GET", "/repos/a/b/issues/x"),
        ("GET", "/issues"),
    ] {
        assert!(!gh(method, target), "{method} {target}");
    }
}

#[test]
fn an_answer_that_is_compressed_however_it_says_so_is_not_passed_on() {
    let given = |encodings: &str| {
        let answer = format!("HTTP/1.1 200 OK\r\n{encodings}Content-Length: 2\r\n\r\nhi");
        let mut job = Vec::new();
        let _ = pass_answer(&mut answer.as_bytes(), &mut job, "stand-in-key", |_| true);
        String::from_utf8(job).unwrap()
    };
    assert!(given("").ends_with("hi"));
    assert!(given("Content-Encoding: identity\r\n").ends_with("hi"));
    for bad in [
        "Content-Encoding: gzip\r\n",
        "Content-Encoding: identity\r\nContent-Encoding: gzip\r\n",
        "Content-Encoding: identity\r\nContent-Encoding: identity\r\n",
        "Content-Encoding: identity, gzip\r\n",
        "Content-Encoding : gzip\r\n",
    ] {
        assert!(!given(bad).ends_with("hi"), "{bad:?}");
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
    // what only begins like it is passed on, late at most; and how much is
    // late says nothing of the key: a guess that begins right and one that
    // does not are held back alike
    let passed = |parts: [&[u8]; 2]| {
        let mut search = Search::for_key("stand-in-key");
        let now: Vec<usize> = parts.iter().map(|part| search.pass(part).unwrap().len()).collect();
        (now, search.held)
    };
    let (right, rest) = passed([b"a guess that ends in stand-", b"up comic"]);
    let (wrong, _) = passed([b"a guess that ends in xxxxx-", b"up comic"]);
    assert_eq!(right, wrong);
    assert!(
        rest.ends_with(b"up comic"),
        "the end is there to be sent when the answer is over"
    );
}
