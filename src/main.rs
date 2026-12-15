#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-alert-system — send desktop notifications.
//!
//! usage: sigmaos-alert-system <command>
//!   send <title> [body] [--urgency low|normal|critical]
//!        [--app-name NAME] [--icon ICON] [--expire SECS]
//!   list   (shows the static urgency reference — no daemon list API)

use std::process::ExitCode;
use std::time::Duration;

use alert_system::{Alert, AlertSystem, Urgency};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-alert-system: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-alert-system send <title> [body] [options]\n\
         \n\
         options:\n\
         \x20 --urgency low|normal|critical   (default normal)\n\
         \x20 --app-name NAME                 sender name\n\
         \x20 --icon ICON                     icon name or path\n\
         \x20 --expire SECS                   auto-expire milliseconds\n\
         \x20 --hint KEY=VALUE                freedesktop hint (repeatable)";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        help();
    }
    if args.first().map(String::as_str) != Some("send") {
        usage();
    }
    let rest = &args[1..];
    let Some(title) = rest.first() else { usage() };
    let mut alert = Alert::new(title.clone(), rest.get(1).cloned().unwrap_or_default());
    // If a second positional exists it was consumed as body; options
    // start after it. Re-scan: title=rest[0], body=rest[1] unless it
    // looks like an option.
    let mut idx = 2;
    if rest.get(1).map(|s| s.starts_with('-')).unwrap_or(false) {
        alert.body = String::new();
        idx = 1;
    }
    while idx < rest.len() {
        let opt = rest[idx].as_str();
        let val = |i: usize| -> Option<String> {
            rest.get(i).cloned().or_else(|| {
                eprintln!("sigmaos-alert-system: {opt} requires a value");
                None
            })
        };
        match opt {
            "--urgency" => {
                let Some(v) = val(idx + 1) else {
                    return ExitCode::FAILURE;
                };
                match Urgency::parse(&v) {
                    Some(u) => alert.urgency = u,
                    None => return fail(format!("bad urgency {v}")),
                }
                idx += 2;
            }
            "--app-name" => {
                let Some(v) = val(idx + 1) else {
                    return ExitCode::FAILURE;
                };
                alert.app_name = Some(v);
                idx += 2;
            }
            "--icon" => {
                let Some(v) = val(idx + 1) else {
                    return ExitCode::FAILURE;
                };
                alert.icon = Some(v);
                idx += 2;
            }
            "--expire" => {
                let Some(v) = val(idx + 1) else {
                    return ExitCode::FAILURE;
                };
                match v.parse::<u64>() {
                    Ok(ms) => alert.expire = Some(Duration::from_millis(ms)),
                    Err(_) => return fail(format!("bad expire {v}")),
                }
                idx += 2;
            }
            "--hint" => {
                let Some(v) = val(idx + 1) else {
                    return ExitCode::FAILURE;
                };
                match v.split_once('=') {
                    Some((k, val)) => alert.hints.push((k.to_string(), val.to_string())),
                    None => return fail(format!("bad hint {v} (want KEY=VALUE)")),
                }
                idx += 2;
            }
            _ => {
                eprintln!("sigmaos-alert-system: unknown option {opt}");
                return ExitCode::FAILURE;
            }
        }
    }

    let sys = AlertSystem::new();
    match sys.send(&alert) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}
