// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The examples in the documents are what the program really prints.

use std::process::Command;
use std::time::{Duration, Instant};

/// The arguments of a command as a shell would take them, of plain words and
/// words between ' '
fn arguments(command: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted) = (vec![], None::<String>, false);
    for c in command.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            ' ' if !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    assert!(!quoted, "a ' is missing in: {command}");
    words.extend(word);
    words
}

/// Runs the examples of a page, and returns how many there are
fn check(page: &str) -> usize {
    let path = format!("{}/{page}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect(&path);
    let mut examples: Vec<(&str, String)> = vec![];
    let mut inside = false;
    for line in text.lines() {
        if let Some(kind) = line.strip_prefix("```") {
            inside = kind == "console";
        } else if let Some(command) = line.strip_prefix("$ ").filter(|_| inside) {
            examples.push((command, String::new()));
        } else if inside {
            let (_, output) = examples.last_mut().expect("a command comes first");
            *output += line;
            *output += "\n";
        }
    }
    for (command, wanted) in &examples {
        let words = arguments(command);
        assert_eq!(words[0], "surd", "{command}");
        let start = Instant::now();
        let done = Command::new(env!("CARGO_BIN_EXE_surd")).args(&words[1..]).output().unwrap();
        let took = start.elapsed();
        let got = [done.stdout, done.stderr].map(|o| String::from_utf8(o).unwrap()).concat();
        assert_eq!(&got, wanted, "{command}");
        assert!(took < Duration::from_secs(5), "{command} took {took:?}");
    }
    examples.len()
}

#[test]
fn proof_page() {
    assert!(check("docs/PROOF.md") > 40);
}

#[test]
fn readme() {
    assert!(check("README.md") > 5);
}
