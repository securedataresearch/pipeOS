//! `pipeos show` and `pipeos press`: a page of this box, and a button of
//! one, asked of the dashboard that runs here (`web::pressed`).

use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use door::{Request, Response};

use super::Done;
use crate::measure::{BEGINS, HEADING, RIGHT};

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
    let asked = Request::Page {
        path: path.into(),
        form: body,
    };
    let answer = match super::ask_within(door, &asked, LONGEST)? {
        Response::Page { said } => said,
        other => return Err(super::unexpected(other)),
    };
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

/// `pipeos measure` for whoever is not the dashboard's own user, as the one
/// who manages the box over ssh is not: the Cluster page's button is
/// pressed, and the page read until the measurement is done. What is
/// printed is the same.
pub fn measure(door: &Path, limit: u64) -> Done {
    let page = |path: &str, form: Option<String>| {
        let asked = Request::Page {
            path: path.into(),
            form,
        };
        match super::ask_within(door, &asked, LONGEST)? {
            Response::Page { said } => Ok(said),
            other => Err(super::unexpected(other)),
        }
    };
    let begun = page("/cluster/count", Some(format!("below={limit}")))?;
    if !begun.starts_with("HTTP/1.1 303") {
        let (_, why) = begun.split_once("\r\n\r\n").unwrap_or((&begun, ""));
        print!("{}", words(why));
        return Ok(ExitCode::FAILURE);
    }
    let mut said = String::new();
    loop {
        let now = page("/cluster/now", None)?;
        let now = words(now.split_once("\r\n\r\n").map_or("", |(_, page)| page));
        let (running, result) = measuring(&now);
        match (running, result) {
            (Some(how), _) => {
                if how != said {
                    eprintln!("{how}");
                    said = how;
                }
            }
            (None, Some(line)) => {
                println!("{line}");
                return Ok(if is_right(line) {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }
            (None, None) => {
                // the page shows a measurement only in a cluster
                let _ = page("/cluster/count/stop", Some(String::new()));
                eprintln!("pipeos: the Cluster page shows no measurement: this box is in no cluster");
                return Ok(ExitCode::FAILURE);
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Of the Cluster page's words: how far a measurement that runs is, and the
/// one line of the last result.
fn measuring(page: &str) -> (Option<String>, Option<&str>) {
    let mut lines = page.lines();
    let running = lines
        .by_ref()
        .position(|line| line == HEADING)
        .and_then(|_| Some(format!("{}: {}", lines.next()?, lines.next()?)));
    let result = page.lines().find(|line| line.starts_with(BEGINS));
    (running, result)
}

/// Whether a result's line says the answer was the published one. It is not
/// always the line's last word: a box that had other work says so after it.
fn is_right(line: &str) -> bool {
    line.split(", ").any(|part| part == RIGHT)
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
            // a choice is sent as its value, which is not what is shown for
            // it: a box is chosen by what it is, and shown by its name
            "option" => {
                if let Some(value) = said("value") {
                    line.push_str(&format!("  choice {value}: "));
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
    use super::{is_right, measuring};

    #[test]
    fn a_measurement_that_runs_is_told_from_the_result_of_the_one_before() {
        let before = "Right: it is what is published\npipeOS record gaps, version 0: below 10^10, 4 boxes, right\n";
        assert_eq!(measuring(before).0, None);
        assert!(measuring(before).1.is_some_and(is_right));
        assert!(is_right(
            "pipeOS record gaps: joining 0.3 ms, right, the box had other work"
        ));
        assert!(!is_right(
            "pipeOS record gaps: joining 0.3 ms, WRONG, the box had other work"
        ));
        let now = format!("Measuring\nEvery box together\n40 percent, 3 seconds\n{before}");
        assert_eq!(
            measuring(&now).0.as_deref(),
            Some("Every box together: 40 percent, 3 seconds")
        );
        assert_eq!(measuring("Cluster\n"), (None, None));
    }

    #[test]
    fn a_page_is_shown_as_its_words_and_what_its_forms_take() {
        let page = r#"<html><style>p{}</style><h1>Cluster</h1><p>Three <b>boxes</b> &amp; one</p><form method="post" action="/cluster/team"><input type="hidden" name="go" value="on"><button>Make a team</button></form><select name="id"><option value="ab12">box-2</option></select>"#;
        assert_eq!(
            super::words(page),
            "Cluster\nThree boxes & one\n[press /cluster/team\nfield go=on\nMake a team\n]\nfield id\nchoice ab12: box-2\n"
        );
        assert_eq!(
            super::typed(&["text=a b&c".into(), "n=1".into()]).unwrap(),
            "text=a%20b%26c&n=1"
        );
    }
}
