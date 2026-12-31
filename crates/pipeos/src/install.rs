//! The installer's screen (#426): asks at the keyboard which stick or drive
//! to make, says what would be erased, asks again (for a drive inside the
//! machine, for its name, #712), and has `pipeosd` make it. The
//! making is the same as on a running box (`crates/pipeosd/src/installer.rs`).

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use door::{BlankStick, Request, Response};

/// Asks until the keyboard is gone, so that several can be made.
pub fn ask(socket: &Path) -> ExitCode {
    println!("\n\npipeOS {}: make a stick\n", release::Version::built_as_text());
    println!("pipeOS can be put on a second USB stick, or on a drive inside this machine,");
    println!("of 8 GB or more. What you choose is erased, and nothing before you have said so.");
    loop {
        let Some(answer) = typed("\nPress Enter when the stick is in (the drive inside needs none): ") else {
            return ExitCode::SUCCESS;
        };
        drop(answer);
        let sticks = match door::ask(socket, &Request::Sticks {}) {
            Ok(Response::Sticks { sticks }) => sticks,
            Ok(Response::Refused { reason }) => {
                println!("The sticks could not be listed: {reason}");
                continue;
            }
            other => {
                println!("The sticks could not be listed: {other:?}");
                continue;
            }
        };
        if sticks.is_empty() {
            println!("Nothing found to write: no USB stick or drive inside of 8 GB or more.");
            continue;
        }
        println!();
        for (number, stick) in (1..).zip(&sticks) {
            println!("  {number}  {}", describe(stick));
        }
        let Some(number) = typed("\nType the number of the one to erase: ") else {
            return ExitCode::SUCCESS;
        };
        let Some(stick) = chosen(&sticks, &number) else {
            println!("Nothing was chosen.");
            continue;
        };
        let name = if stick.internal {
            println!("\nYou are about to erase {}", describe(stick));
            println!("Everything on it will be lost: any other system on it, and all its files.");
            println!("To erase it, type its name as shown here: {}", stick.what);
            match typed("Name: ") {
                None => return ExitCode::SUCCESS,
                Some(answer) if answer == stick.what => Some(answer),
                Some(_) => {
                    println!("That is not its name. Nothing was erased.");
                    continue;
                }
            }
        } else {
            println!("\nEverything on this stick will be erased: {}", describe(stick));
            match typed("Type yes to erase it: ") {
                None => return ExitCode::SUCCESS,
                Some(answer) if answer == "yes" => None,
                Some(_) => {
                    println!("Nothing was erased.");
                    continue;
                }
            }
        };
        if stick.internal {
            println!("\nWriting the drive. This can take several minutes. Leave the installer's stick in.");
        } else {
            println!("\nMaking the stick. This can take several minutes. Leave both sticks in.");
        }
        let request = Request::MakeStick {
            stick: stick.id.clone(),
            name,
        };
        match door::ask_within(socket, &request, door::UPDATE_LIMIT) {
            Ok(Response::StickMade {}) if stick.internal => {
                println!("\nThe drive is ready.");
                println!("Switch this machine off, take the installer's stick out, and switch it on.");
            }
            Ok(Response::StickMade {}) => {
                println!("\nThe stick is ready.");
                println!("Switch this machine off, take the installer's stick out, and switch it on.");
                println!("Or make another: put the next stick in.");
            }
            Ok(Response::Refused { reason }) => println!("\nIt was not made: {reason}"),
            other => println!("\nIt was not made: {other:?}"),
        }
    }
}

pub fn describe(stick: &BlankStick) -> String {
    let holds = if stick.empty { "empty" } else { "has something on it" };
    let inside = if stick.internal {
        "the drive inside this machine: "
    } else {
        ""
    };
    format!("{inside}{}, {} GB, {holds}", stick.what, stick.size / 1_000_000_000)
}

/// The stick a number typed means: only one on the list.
fn chosen<'a>(sticks: &'a [BlankStick], typed: &str) -> Option<&'a BlankStick> {
    sticks.get(typed.parse::<usize>().ok()?.checked_sub(1)?)
}

/// A line from the keyboard, or nothing when there is no more to come.
fn typed(prompt: &str) -> Option<String> {
    print!("{prompt}");
    io::stdout().flush().ok()?;
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_owned()),
    }
}
