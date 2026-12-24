//! The parts every page is made of (`docs/style.md`). A page uses these and
//! writes no markup for them itself.

use door::{Account, Role};

use super::help::{self, Warning};

/// Text as it is written in a page: nothing in it is taken for markup.
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            other => out.push(other),
        }
    }
    out
}

/// An icon, by name, with its colour's class: "", "ok", "bad" or "big".
pub fn icon(name: &str, class: &str) -> String {
    let line = match name {
        "home" => "M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z",
        "down" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7.500v8M8.500 12.500l3.500 3.500 3.500-3.500",
        "boxes" => "M3 4h18v6H3zM3 14h18v6H3zM6.500 7h.01M6.500 17h.01",
        "box" => "M3 8h18v8H3zM6.500 12h.01M11 12h7",
        "person" => "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 20.500c.5-4 3.500-5.500 8-5.500s7.500 1.500 8 5.500",
        "key" => "M8 11a4.500 4.500 0 1 0 0 9 4.500 4.500 0 0 0 0-9zM11.300 12.200L20 3.500M16 7.500l3 3",
        "clock" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3.5 2",
        "yes" => "M5 12.500l4.500 4.500L19 7",
        "no" => "M6 6l12 12M18 6L6 18",
        "world" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c-5 5-5 13 0 18M12 3c5 5 5 13 0 18",
        "file" => "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
        "help" => {
            "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM9.500 9.500a2.500 2.500 0 1 1 3.500 2.300c-.7.300-1 .9-1 1.700M12 17h.01"
        }
        "menu" => "M4 7h16M4 12h16M4 17h16",
        _ => "",
    };
    format!(r#"<svg class="i {class}" viewBox="0 0 24 24" aria-hidden="true"><path d="{line}"/></svg>"#)
}

/// The picture of the box, with a mark that says how it is.
pub fn picture(well: bool) -> String {
    let (colour, mark) = if well {
        ("#26a269", "M5 12.500l4.500 4.500L19 7")
    } else {
        ("#c01c28", "M12 5v8M12 18.500v.01")
    };
    format!(
        r##"<svg class="machine" viewBox="0 0 152 104" aria-hidden="true"><rect x="8" y="22" width="128" height="62" rx="11" fill="#17181c"/><rect x="8" y="16" width="128" height="62" rx="11" fill="#45474f"/><rect x="8" y="16" width="128" height="62" rx="11" fill="none" stroke="#fff" stroke-opacity=".13" stroke-width="2"/><g fill="#2b2c32"><rect x="56" y="30" width="66" height="5" rx="2.5"/><rect x="56" y="40" width="66" height="5" rx="2.5"/><rect x="56" y="50" width="66" height="5" rx="2.5"/><rect x="56" y="62" width="14" height="6" rx="1.5"/><rect x="75" y="62" width="14" height="6" rx="1.5"/></g><circle cx="32" cy="47" r="12" fill="#2b2c32"/><circle cx="32" cy="47" r="7" fill="none" stroke="#57e389" stroke-width="3"/><circle cx="130" cy="80" r="20" fill="{colour}" stroke="var(--window)" stroke-width="4"/><g transform="translate(116.800 66.800) scale(1.1)"><path d="{mark}" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/></g></svg>"##
    )
}

/// A row: an icon, a name, a second line, and one thing at the end, which is
/// markup already.
pub fn row(icon: &str, name: &str, second: &str, end: &str) -> String {
    a_row(icon, name, second, "", end)
}

/// A row that warns: under its second line, the way to what to do.
pub fn warning_row(icon: &str, name: &str, second: &str, end: &str, warning: Warning) -> String {
    a_row(icon, name, second, &help::link(warning), end)
}

fn a_row(icon: &str, name: &str, second: &str, link: &str, end: &str) -> String {
    let second = if second.is_empty() {
        String::new()
    } else {
        format!("<small>{}</small>", esc(second))
    };
    format!(
        r#"<li><div class="row">{icon}<span class="text"><b>{}</b>{second}{link}</span>{end}</div></li>"#,
        esc(name)
    )
}

/// A row that is a link, whole.
pub fn page_link(icon: &str, name: &str, to: &str) -> String {
    format!(
        r#"<li><a class="row" href="{}">{icon}<span class="text"><b>{}</b></span></a></li>"#,
        esc(to),
        esc(name)
    )
}

/// A row to type in. `more` is further attributes of the field.
pub fn field(label: &str, name: &str, kind: &str, value: &str, more: &str) -> String {
    entry(label, &input(kind, name, value, &format!("required {more}")))
}

// ---- the verdict

/// The first thing on a page: the picture of the box, or an icon, a title
/// and a line or two. This one is for a page that has its title already.
pub fn verdict(picture: &str, title: &str, text: &str) -> String {
    format!(
        r#"<section class="hero">{picture}<h2>{}</h2><p class="quiet">{}</p></section>"#,
        esc(title),
        esc(text)
    )
}

/// The same where its title is the page's.
pub fn hero(picture: &str, title: &str, text: &str) -> String {
    format!(
        r#"<section class="hero">{picture}<h1 class="t">{}</h1><p class="quiet">{}</p></section>"#,
        esc(title),
        esc(text)
    )
}

// ---- buttons and the forms they send

/// How a button looks.
#[derive(Clone, Copy)]
pub enum Look {
    Soft,
    /// The one for the thing to do next.
    Main,
    /// The main button in its large round-ended form.
    Big,
    /// Large and round-ended, and not the main one.
    Wide,
    /// Without a ground of its own.
    Flat,
}

impl Look {
    fn class(self) -> &'static str {
        match self {
            Look::Soft => "btn",
            Look::Main => "btn main",
            Look::Big => "btn main pill",
            Look::Wide => "btn pill",
            Look::Flat => "btn flat",
        }
    }
}

/// A button, which sends the form it is in.
pub fn button(look: Look, words: &str) -> String {
    format!(r#"<button class="{}">{}</button>"#, look.class(), esc(words))
}

/// One whose name, for a screen reader, says more than its words.
pub fn labelled_button(look: Look, label: &str, words: &str) -> String {
    format!(
        r#"<button class="{}" aria-label="{}">{}</button>"#,
        look.class(),
        esc(label),
        esc(words)
    )
}

/// One that says by `name` and `value` which of a form's buttons it was.
pub fn choosing_button(look: Look, name: &str, value: &str, words: &str) -> String {
    format!(
        r#"<button class="{}" name="{name}" value="{}">{}</button>"#,
        look.class(),
        esc(value),
        esc(words)
    )
}

/// A button nobody sees, first in a form: the Enter key presses it, so that
/// Enter gives no answer by accident.
pub const NO_ENTER: &str = "<button disabled hidden></button>";

/// A link that looks like a button.
pub fn link_button(look: Look, to: &str, words: &str) -> String {
    format!(r#"<a class="{}" href="{}">{}</a>"#, look.class(), esc(to), esc(words))
}

/// A link button whose name, for a screen reader, says more than its words.
pub fn labelled_link(look: Look, label: &str, to: &str, words: &str) -> String {
    format!(
        r#"<a class="{}" href="{}" aria-label="{}">{}</a>"#,
        look.class(),
        esc(to),
        esc(label),
        esc(words)
    )
}

/// A link in a line of words.
pub fn text_link(to: &str, words: &str) -> String {
    format!(r#"<a href="{}">{}</a>"#, esc(to), esc(words))
}

/// Buttons on a line of their own.
pub fn buttons(inside: &str) -> String {
    format!(r#"<div class="go">{inside}</div>"#)
}

/// Two answers side by side, each a form of its own, the safe one first.
pub fn answers(inside: &str) -> String {
    format!(r#"<div class="answers">{inside}</div>"#)
}

/// A button by itself, as it is at the end of a row: `hidden` goes with the
/// press, and `more` is further attributes of the form.
pub fn press(to: &str, more: &str, hidden: &str, button: &str) -> String {
    format!(r#"<form method="post" action="{to}"{more}>{hidden}{button}</form>"#)
}

/// A form of a page: lists to fill in, and under them what sends it.
pub fn form_of(to: &str, more: &str, inside: &str) -> String {
    format!(r#"<form method="post" action="{to}" class="form"{more}>{inside}</form>"#)
}

/// What is typed, and the page's main button.
pub fn form(to: &str, inside: &str, words: &str) -> String {
    form_of(to, "", &format!("{inside}{}", buttons(&button(Look::Big, words))))
}

/// The same with a quiet button, where a page has more than one form.
pub fn small_form(to: &str, inside: &str, words: &str) -> String {
    form_of(to, "", &format!("{inside}{}", buttons(&button(Look::Soft, words))))
}

/// The same form, with further attributes before all others.
pub fn first_in_form(form: &str, attributes: &str) -> String {
    form.replacen("<form ", &format!("<form {attributes} "), 1)
}

/// What a form sends that nobody types.
pub fn hidden(name: &str, value: &str) -> String {
    format!(r#"<input type="hidden" name="{name}" value="{}">"#, esc(value))
}

// ---- fields and choices

/// A row with its label above what is typed or chosen.
pub fn entry(label: &str, control: &str) -> String {
    format!(
        r#"<li><label class="entry"><span>{}</span>{control}</label></li>"#,
        esc(label)
    )
}

/// What is typed into. `more` is further attributes of it.
pub fn input(kind: &str, name: &str, value: &str, more: &str) -> String {
    format!(r#"<input type="{kind}" name="{name}" value="{}" {more}>"#, esc(value))
}

/// The same for a secret or a file, which no page puts a value in.
pub fn empty_input(kind: &str, name: &str, more: &str) -> String {
    format!(r#"<input type="{kind}" name="{name}" {more}>"#)
}

/// A row to type several lines in.
pub fn lines_field(label: &str, name: &str, more: &str, text: &str) -> String {
    // the first line end in a text area is not part of what is in it
    let control = format!("<textarea name=\"{name}\" {more}>\n{}</textarea>", esc(text));
    entry(label, &control)
}

/// One of the things a [`select`] offers, which is sent as `value` where
/// that is not its words.
pub fn option(value: Option<&str>, words: &str) -> String {
    let value = value.map_or_else(String::new, |value| format!(r#" value="{}""#, esc(value)));
    format!("<option{value}>{}</option>", esc(words))
}

/// A row to choose one of a list in.
pub fn select(label: &str, name: &str, options: &str) -> String {
    entry(label, &format!(r#"<select name="{name}">{options}</select>"#))
}

fn mark(kind: &str, name: &str, more: &str) -> String {
    format!(r#"<input type="{kind}" name="{}" {more}>"#, esc(name))
}

fn chosen_words(words: &str, second: &str) -> String {
    let second = if second.is_empty() {
        String::new()
    } else {
        format!("<small>{}</small>", esc(second))
    };
    format!(r#"<span class="text"><b>{}</b>{second}</span>"#, esc(words))
}

/// A row with a square mark (`checkbox`) or a round one (`radio`). `more`
/// is further attributes of the mark.
pub fn choice(kind: &str, name: &str, more: &str, words: &str, second: &str) -> String {
    format!(
        r#"<li><label class="row">{}{}</label></li>"#,
        mark(kind, name, more),
        chosen_words(words, second)
    )
}

/// The same with the mark at the end.
pub fn choice_at_end(kind: &str, name: &str, more: &str, words: &str) -> String {
    format!(
        r#"<li><label class="row">{}{}</label></li>"#,
        chosen_words(words, ""),
        mark(kind, name, more)
    )
}

/// A square mark, ticked, under a field: something about what is typed
/// there.
pub fn tick_under(name: &str, words: &str) -> String {
    format!(
        r#"<label class="quiet"><input type="checkbox" name="{name}" checked> {}</label>"#,
        esc(words)
    )
}

/// A row that is a form by itself: what is typed, and its button at the end.
pub fn typed_row(to: &str, more: &str, hidden: &str, typed: &str, button: &str) -> String {
    format!(
        r#"<li><form class="row" method="post" action="{to}"{more}>{hidden}<span class="text">{typed}</span>{button}</form></li>"#
    )
}

// ---- more of what a list holds

/// A word at the end of a row: how it stands. `colour` is "ok", "bad" or
/// "quiet", or "" for a word or a number that is in the colour of the text.
pub fn status(colour: &str, word: &str) -> String {
    let class = if colour.is_empty() {
        String::new()
    } else {
        format!(r#" class="{colour}""#)
    };
    format!("<span{class}>{}</span>", esc(word))
}

/// A quiet line of words inside a row.
pub fn aside(words: &str) -> String {
    format!(r#"<span class="quiet">{}</span>"#, esc(words))
}

/// A row of nothing but words somebody wrote, as they laid them out.
pub fn words_row(words: &str) -> String {
    let lines: Vec<String> = words.lines().map(esc).collect();
    format!(
        r#"<li><div class="row"><span class="text">{}</span></div></li>"#,
        lines.join("<br>")
    )
}

/// A row of what a program printed, quietly, a line under a line.
pub fn printed_row(printed: &str) -> String {
    let lines: String = printed
        .lines()
        .map(|line| format!("<small>{}</small>", esc(line)))
        .collect();
    format!(r#"<li><div class="row"><span class="text">{lines}</span></div></li>"#)
}

/// A line of a list that is taken whole to be copied elsewhere.
pub fn copy_line(text: &str) -> String {
    format!(r#"<li><p class="result">{}</p></li>"#, esc(text))
}

/// The words of a recovery code, numbered in their order.
pub fn code_words(code: &str) -> String {
    let words: String = code.split(' ').map(|word| format!("<li>{}</li>", esc(word))).collect();
    format!(r#"<div class="list"><ol class="code">{words}</ol></div>"#)
}

/// The numbers of a measurement as a strip, each piece in the colour of the
/// box that did it, and under it which colour is which box's. A box is told
/// by its place, from 0.
pub fn strip(label: &str, pieces: &[Option<usize>], boxes: &[String]) -> String {
    let piece = |(at, who): (usize, &Option<usize>)| {
        let class = who.map_or_else(|| "none".into(), |who| format!("b{}", who % 8));
        format!(r#"<rect class="{class}" x="{at}" width="1.05" height="1"/>"#)
    };
    let bars: String = pieces.iter().enumerate().map(piece).collect();
    let name = |(at, said): (usize, &String)| {
        format!(
            r#"<span><svg class="dot" viewBox="0 0 1 1" aria-hidden="true"><rect class="b{}" width="1" height="1"/></svg>{}</span>"#,
            at % 8,
            esc(said)
        )
    };
    let names: String = boxes.iter().enumerate().map(name).collect();
    format!(
        r#"<li><div class="strip"><svg viewBox="0 0 {} 1" preserveAspectRatio="none" role="img" aria-label="{}"><rect class="none" width="100%" height="1"/>{bars}</svg><p class="quiet">{names}</p></div></li>"#,
        pieces.len().max(1),
        esc(label)
    )
}

/// A list under its title, with a line of help under it.
pub fn group(title: &str, rows: &str, hint: &str) -> String {
    let title = if title.is_empty() {
        String::new()
    } else {
        format!("<h2>{}</h2>", esc(title))
    };
    let hint = if hint.is_empty() {
        String::new()
    } else {
        format!(r#"<p class="hint">{}</p>"#, esc(hint))
    };
    format!(r#"<section class="group">{title}<ul class="list">{rows}</ul>{hint}</section>"#)
}

// ---- words outside a list

/// A title over more than one list.
pub fn heading(words: &str) -> String {
    format!("<h2>{}</h2>", esc(words))
}

/// The title of a page that is words to read.
pub fn title(words: &str) -> String {
    format!("<h1>{}</h1>", esc(words))
}

/// A line of help by itself, which is markup already.
pub fn hint_line(markup: &str) -> String {
    format!(r#"<p class="hint">{markup}</p>"#)
}

/// A quiet line under a button.
pub fn quiet(words: &str) -> String {
    format!(r#"<p class="quiet">{}</p>"#, esc(words))
}

/// What is wrong, announced, without the way to what to do: whoever uses it
/// gives that beside it.
pub fn alert(words: &str) -> String {
    format!(r#"<p class="bad" role="alert">{}</p>"#, esc(words))
}

/// The link a warning has to its help page.
pub fn what_to_do(to: &str) -> String {
    format!(r#"<a class="todo" href="{}">What to do</a>"#, esc(to))
}

/// The same on a line of its own, under a verdict.
pub fn what_to_do_line(link: &str) -> String {
    format!(r#"<p class="go">{link}</p>"#)
}

// ---- help, and what is printed

/// A numbered list of what to do.
pub fn steps(steps: &[&str]) -> String {
    let steps: String = steps.iter().map(|step| format!("<li>{}</li>", esc(step))).collect();
    format!(r#"<ol class="steps">{steps}</ol>"#)
}

/// A line of words to read, on a help page or a handout.
pub fn paragraph(words: &str) -> String {
    format!("<p>{}</p>", esc(words))
}

/// The same with what it is about in front.
pub fn named_paragraph(name: &str, words: &str) -> String {
    format!("<p><b>{}:</b> {}</p>", esc(name), esc(words))
}

/// What a help page says.
pub fn manual(inside: &str) -> String {
    format!(r#"<div class="manual">{inside}</div>"#)
}

/// What a handout says on the screen and not on paper, which is markup
/// already.
pub fn on_screen_only(markup: &str) -> String {
    format!(r#"<p class="screen">{markup}</p>"#)
}

/// A task of a handout, which is on one sheet where it fits.
pub fn sheet_task(title: &str, body: &str) -> String {
    format!("<section>{}{body}</section>", heading(title))
}

// ---- what changes by itself

/// A part of a page that is asked for again from `from`, and announced when
/// it is another.
pub fn live(from: &str, inside: &str) -> String {
    format!(r#"<div class="live" data-live="{from}" aria-live="polite">{inside}</div>"#)
}

/// What is on the screen while the box restarts: the page goes on by itself
/// when the box is back.
pub fn restarting(inside: &str) -> String {
    format!("<div data-restarts>{inside}</div>")
}

/// What went wrong, said where a person reads next, and what to do.
pub fn problem(why: &str, warning: Warning) -> String {
    let mut letters = why.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    let rest = letters.as_str().trim_end_matches('.');
    format!(
        r#"<p class="bad" role="alert">{}. {}</p>"#,
        esc(&format!("{}{rest}", first.to_uppercase())),
        help::link(warning)
    )
}

/// A page with nothing beside it: setup and signing in. `step` is which of
/// how many, for setup.
pub fn alone(title: &str, step: Option<(usize, usize)>, body: &str) -> String {
    let (bar, dots) = match step {
        None => (String::new(), String::new()),
        Some((now, of)) => {
            let dots: String = (1..=of)
                .map(|i| if i == now { r#"<i class="now"></i>"# } else { "<i></i>" })
                .collect();
            (
                format!("<p>Step {now} of {of}</p>"),
                format!(r#"<div class="dots" aria-hidden="true">{dots}</div>"#),
            )
        }
    };
    whole(
        title,
        &format!(
            r#"<main class="setup"><header class="bar">{bar}</header><div class="column">{body}{dots}</div></main>"#
        ),
    )
}

/// A page to be printed: nothing beside it, black on white, and each
/// `section` on one sheet where it fits.
pub fn paper(title: &str, body: &str) -> String {
    whole(title, &format!(r#"<main class="paper">{body}</main>"#))
}

/// The pages in the sidebar: address, name and icon.
const PAGES: &[(&str, &str, &str)] = &[
    ("/", "Home", "home"),
    (CLUSTER, "Cluster", "boxes"),
    ("/jobs", "Jobs", "clock"),
    ("/files", "Files", "file"),
    ("/results", "Results", "file"),
    ("/requests", "Requests", "person"),
    ("/updates", "Updates", "down"),
    ("/backup", "Backup", "down"),
    ("/secrets", "Secrets", "key"),
    ("/usage", "Usage", "clock"),
    ("/leaving", "What leaves this box", "world"),
    ("/users", "Users", "person"),
    (help::INDEX, "Help", "help"),
];

/// The page that a box by itself does not have.
const CLUSTER: &str = "/cluster";

/// Where a page is shown: on which box, and whether that is in a cluster.
pub struct On<'a> {
    pub box_name: &'a str,
    pub in_a_cluster: bool,
    /// What this box does in the team, if it was given a role.
    pub role: Option<&'static str>,
    /// The box that answers to `pipeos.local` in the cluster, if one is known to.
    pub holder: Option<Holder>,
}

/// Which box of a cluster answers to `pipeos.local`.
pub enum Holder {
    ThisBox,
    Another(String),
}

/// A page of the dashboard. The sidebar has the pages this person may open.
pub fn page(on: &On<'_>, who: &Account, at: &str, title: &str, body: &str) -> String {
    let links: String = PAGES
        .iter()
        .filter(|page| on.in_a_cluster || page.0 != CLUSTER)
        .filter(|page| super::routes::who_may("GET", page.0).includes(Some(who.role)))
        .map(|(address, name, picture)| {
            let current = if *address == at { r#" aria-current="page""# } else { "" };
            format!(
                r#"<li><a href="{address}"{current}>{}{name}</a></li>"#,
                icon(picture, "")
            )
        })
        .collect();
    let body = format!(
        r#"<div class="frame"><div class="side" id="side"><p class="name">{name}<small>pipeOS {version}</small>{role}{holder}</p><nav aria-label="Pages"><ul>{links}</ul><ul><li><a href="/me"{me}>{person}{who}</a></li></ul></nav></div><main><header class="bar"><button class="btn flat menu" aria-expanded="false" aria-controls="side" aria-label="Pages">{menu}</button><h1>{title}</h1></header><div class="column">{body}</div></main></div>"#,
        name = esc(on.box_name),
        holder = match &on.holder {
            Some(Holder::ThisBox) => "<small>Answers to pipeos.local</small>".to_string(),
            Some(Holder::Another(name)) => format!("<small>pipeos.local is {}</small>", esc(name)),
            None => String::new(),
        },
        role = on
            .role
            .map_or_else(String::new, |role| format!("<small>{role}</small>")),
        version = release::Version::built_as_text(),
        me = if at == "/me" { r#" aria-current="page""# } else { "" },
        person = icon("person", ""),
        who = esc(&who.name),
        menu = icon("menu", ""),
        title = esc(title),
    );
    whole(&format!("{title} - {}", on.box_name), &body)
}

/// Whether this person's role is an Owner's.
pub fn is_owner(who: &Account) -> bool {
    who.role == Role::Owner
}

fn whole(title: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{}</title>
<link rel="stylesheet" href="/box.css">
<script src="/box.js" defer></script>
</head>
<body>
{body}
</body>
</html>
"#,
        esc(title)
    )
}
