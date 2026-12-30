// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Surd, a calculator that keeps numbers exact.

mod engine;
mod evaluate;
mod exact;
mod factor;
mod fail;
mod interval;
mod parse;
mod show;
#[cfg(test)]
mod tests;
mod window;
mod worker;

use std::process::ExitCode;

const USAGE: &str = "\
Surd, a calculator that keeps numbers exact

  surd                       open the window
  surd FORMULA...            work out formulas, like surd '2^100 / 3'
  surd -d N FORMULA...       with N digits of numbers that don't end
  surd --degrees FORMULA...  with angles in degrees
  surd --version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => ExitCode::from(window::run().get()),
        ["--worker"] => {
            worker::run();
            ExitCode::SUCCESS
        }
        ["-h" | "--help"] => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        ["-V" | "--version"] => {
            println!("surd {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => print_results(args),
    }
}

fn print_results(args: Vec<String>) -> ExitCode {
    let (mut degrees, mut digits, mut formulas) = (false, 20, vec![]);
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--degrees" => degrees = true,
            "-d" | "--digits" => match args.next().and_then(|n| n.parse().ok()) {
                Some(n @ 5..=900) => digits = n,
                _ => {
                    eprintln!("surd: -d takes a number of digits, from 5 to 900");
                    return ExitCode::from(2);
                }
            },
            "--" => formulas.extend(args.by_ref()),
            // -5 + 3 is a formula
            _ if arg.starts_with("--") => {
                eprint!("surd: there is no option {arg}\n\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => formulas.push(arg),
        }
    }
    let fine = worker::with_room(move || {
        let mut fine = true;
        let mut variables = std::collections::HashMap::new();
        for text in formulas {
            match worker::work(&text, degrees, digits, variables.clone()) {
                Ok(worked) => {
                    let shown = &worked.shown;
                    let full = shown
                        .rows
                        .iter()
                        .find(|r| r.label == show::IN_FULL && r.copy.len() <= show::ALL_DIGITS + 1);
                    for line in &shown.lines {
                        match full {
                            // there is room for all of its digits here
                            Some(full) if line.label == "≈" => println!("= {}", full.copy),
                            _ => {
                                let text = format!("{} {}", line.label, show::plain(&line.pieces));
                                println!("{}", text.trim());
                            }
                        }
                    }
                    for note in shown.notes.iter().filter(|n| *n != show::GOES_ON) {
                        eprintln!("surd: {note}");
                    }
                    if let Ok(n) = worked.value.number() {
                        if !worked.name.is_empty() {
                            variables.insert(worked.name, n.clone());
                        }
                        variables.insert("ans".into(), n);
                    }
                }
                Err(why) => {
                    eprintln!("surd: {why}");
                    fine = false;
                }
            }
        }
        fine
    });
    if fine == Some(true) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
