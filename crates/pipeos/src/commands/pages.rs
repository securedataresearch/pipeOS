//! `pipeos show` and `pipeos press`: a page of this box, and a button of
//! one, asked of the dashboard that runs here (`web::pressed`).

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use super::Done;

/// How long a button may take: fetching the assistant is the slowest.
const LONGEST: Duration = Duration::from_secs(1800);

pub fn ask(door: &Path, path: &str, form: Option<Vec<String>>) -> Done {
    let failed = |why: String| {
        eprintln!("pipeos: {why}");
        ExitCode::FAILURE
    };
    let body = match &form {
        None => None,
        Some(fields) => Some(typed(fields).map_err(failed)?),
    };
    let at = crate::web::pressed::place(door);
    let answer = send(&at, path, body.as_deref()).map_err(|why| {
        failed(format!(
            "the dashboard was not asked at {}: {why}. This is for the user ssh logs in as, on a box whose pages are up",
            at.display()
        ))
    })?;
    let (head, page) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    let status: u16 = head
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap_or(0);
    let to = head.lines().find_map(|line| line.strip_prefix("Location: "));
    match (status, to) {
        (303, Some(to)) if form.is_some() => println!("done; the browser would now show {to}"),
        (303, Some(to)) => println!("that page leads to {to}"),
        _ => print!("{}", words(page)),
    }
    // a button that did what it was pressed for sends the browser on; a
    // page in its place says why not, or asks for more
    Ok(if status == 303 || (status == 200 && form.is_none()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The form as a browser sends it. A value of `-` is what was piped in.
fn typed(fields: &[String]) -> Result<String, String> {
    let mut body = String::new();
    for field in fields {
        let (name, value) = field
            .split_once('=')
            .ok_or_else(|| format!("'{field}' is not FIELD=VALUE"))?;
        let piped;
        let value = if value == "-" {
            let mut all = String::new();
            std::io::stdin()
                .read_to_string(&mut all)
                .map_err(|why| format!("what was piped in: {why}"))?;
            piped = all;
            piped.trim_end_matches(['\n', '\r'])
        } else {
            value
        };
        if !body.is_empty() {
            body.push('&');
        }
        let _ = write!(body, "{}={}", encoded(name), encoded(value));
    }
    Ok(body)
}

fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn send(at: &Path, path: &str, body: Option<&str>) -> std::io::Result<String> {
    let mut stream = UnixStream::connect(at)?;
    stream.set_read_timeout(Some(LONGEST))?;
    let asked = match body {
        None => format!("GET {path} HTTP/1.1\r\nHost: pipeos.local\r\n\r\n"),
        Some(body) => format!(
            "POST {path} HTTP/1.1\r\nHost: pipeos.local\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    };
    stream.write_all(asked.as_bytes())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

/// A page as its words, a line for each piece: what a person reads there,
/// without what a browser draws it with.
fn words(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    // what is not for reading
    let mut kept = String::new();
    while let Some(at) = rest.find("<s") {
        let closes = ["<script", "<style", "<svg"]
            .iter()
            .find(|opens| rest[at..].starts_with(**opens))
            .map(|opens| format!("</{}>", &opens[1..]));
        match closes.and_then(|closes| rest[at..].find(&closes).map(|end| at + end + closes.len())) {
            Some(end) => {
                kept.push_str(&rest[..at]);
                rest = &rest[end..];
            }
            None => {
                kept.push_str(&rest[..at + 2]);
                rest = &rest[at + 2..];
            }
        }
    }
    kept.push_str(rest);
    let mut line = String::new();
    let end = |line: &mut String, out: &mut String| {
        let said = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !said.is_empty() {
            out.push_str(&said);
            out.push('\n');
        }
        line.clear();
    };
    let mut pieces = kept.split('<');
    line.push_str(pieces.next().unwrap_or_default());
    for piece in pieces {
        let (tag, text) = piece.split_once('>').unwrap_or((piece, ""));
        // what a form would send is said too: it is what `press` is given
        let said = |name: &str| {
            tag.split_once(&format!("{name}=\""))
                .and_then(|(_, after)| after.split_once('"'))
                .map(|(value, _)| value)
        };
        let kind = tag.split_whitespace().next().unwrap_or_default();
        if !matches!(
            kind.trim_start_matches('/'),
            "b" | "strong" | "em" | "span" | "a" | "code" | "i"
        ) {
            end(&mut line, &mut out);
        }
        match kind {
            "form" => line.push_str(&format!("[press {}", said("action").unwrap_or("?"))),
            "input" | "select" | "textarea" => {
                if let Some(name) = said("name") {
                    line.push_str(&format!(
                        "  field {name}{}",
                        said("value").map(|v| format!("={v}")).unwrap_or_default()
                    ));
                }
            }
            "/form" => line.push(']'),
            _ => {}
        }
        if matches!(kind, "form" | "input" | "select" | "textarea" | "/form") {
            end(&mut line, &mut out);
        }
        line.push_str(text);
    }
    end(&mut line, &mut out);
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_page_is_shown_as_its_words_and_what_its_forms_take() {
        let page = r#"<html><style>p{}</style><h1>Cluster</h1><p>Three <b>boxes</b> &amp; one</p><form method="post" action="/cluster/team"><input type="hidden" name="go" value="on"><button>Make a team</button></form>"#;
        assert_eq!(
            super::words(page),
            "Cluster\nThree boxes & one\n[press /cluster/team\nfield go=on\nMake a team\n]\n"
        );
        assert_eq!(
            super::typed(&["text=a b&c".into(), "n=1".into()]).unwrap(),
            "text=a%20b%26c&n=1"
        );
    }
}
