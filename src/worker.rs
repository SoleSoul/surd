// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The process that calculates. The window stops it when it takes too long,
//! which a thread couldn't be.
//!
//! A request and an answer are a line each, of fields with tabs between them.

use crate::evaluate::{Context, Value, evaluate};
use crate::exact::{Atom, Mono, Num, Terms, integer};
use crate::fail::{Fail, R};
use crate::interval;
use crate::parse::Node;
use crate::show::{self, Shown, markup, plain};
use rug::{Integer, Rational};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// What the process may use, in bytes
const MEMORY: u64 = 2 << 30;
/// For calculations on formulas and numbers with many levels. Only what is
/// used of it takes memory
const STACK: usize = 256 << 20;

// ---- lines of fields

pub fn join<S: AsRef<str>>(fields: &[S]) -> String {
    let escaped: Vec<String> = fields
        .iter()
        .map(|f| {
            f.as_ref()
                .replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
        })
        .collect();
    escaped.join("\t") + "\n"
}

pub fn split(line: &str) -> Vec<String> {
    line.trim_end_matches('\n')
        .split('\t')
        .map(|field| {
            let mut out = String::new();
            let mut chars = field.chars();
            while let Some(c) = chars.next() {
                out.push(match c {
                    '\\' => match chars.next() {
                        Some('t') => '\t',
                        Some('n') => '\n',
                        Some('r') => '\r',
                        Some(c) => c,
                        None => break,
                    },
                    c => c,
                });
            }
            out
        })
        .collect()
}

// ---- numbers as text, for the variables that outlive the process

fn write_num(n: &Num, out: &mut Vec<String>) {
    out.push(n.terms().len().to_string());
    for (m, c) in n.terms() {
        out.push(c.to_string_radix(32));
        out.push(m.len().to_string());
        for (a, e) in m {
            write_atom(a, out);
            write_num(e, out);
        }
    }
}

fn write_atom(a: &Atom, out: &mut Vec<String>) {
    let (name, x) = match a {
        Atom::E => ("e", None),
        Atom::Pi => ("pi", None),
        Atom::Int(n) => {
            out.push("int".into());
            return out.push(n.to_string_radix(32));
        }
        Atom::LnAtom(a) => {
            out.push("ln-atom".into());
            return write_atom(a, out);
        }
        Atom::Asin(x) => ("asin", Some(x)),
        Atom::Atan(x) => ("atan", Some(x)),
        Atom::Cos(x) => ("cos", Some(x)),
        Atom::Fact(x) => ("fact", Some(x)),
        Atom::Ln(x) => ("ln", Some(x)),
        Atom::Sin(x) => ("sin", Some(x)),
        Atom::Sum(x) => ("sum", Some(x)),
    };
    out.push(name.into());
    if let Some(x) = x {
        write_num(x, out);
    }
}

pub fn to_text(n: &Num) -> String {
    let mut out = vec![];
    write_num(n, &mut out);
    out.join(" ")
}

fn read_num<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<Num> {
    let mut terms = Terms::new();
    for _ in 0..words.next()?.parse::<usize>().ok()? {
        let c = Rational::from_str_radix(words.next()?, 32).ok()?;
        let mut m = Mono::new();
        for _ in 0..words.next()?.parse::<usize>().ok()? {
            m.push((read_atom(words)?, read_num(words)?));
        }
        terms.insert(m, c);
    }
    Some(Num::from_terms(terms))
}

fn read_atom<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<Atom> {
    Some(match words.next()? {
        "e" => Atom::E,
        "pi" => Atom::Pi,
        "int" => Atom::Int(Integer::from_str_radix(words.next()?, 32).ok()?),
        "ln-atom" => Atom::LnAtom(read_atom(words)?.into()),
        "asin" => Atom::Asin(read_num(words)?),
        "atan" => Atom::Atan(read_num(words)?),
        "cos" => Atom::Cos(read_num(words)?),
        "fact" => Atom::Fact(read_num(words)?),
        "ln" => Atom::Ln(read_num(words)?),
        "sin" => Atom::Sin(read_num(words)?),
        "sum" => Atom::Sum(read_num(words)?),
        _ => return None,
    })
}

pub fn from_text(text: &str) -> Option<Num> {
    read_num(&mut text.split(' '))
}

// ---- requests and replies

pub struct Request {
    pub text: String,
    pub degrees: bool,
    pub digits: usize,
    /// Names and numbers, as text
    pub variables: Vec<(String, String)>,
}

impl Request {
    pub fn to_line(&self, id: u64) -> String {
        let mut fields = vec![
            id.to_string(),
            u8::from(self.degrees).to_string(),
            self.digits.to_string(),
            self.text.clone(),
        ];
        for (name, value) in &self.variables {
            fields.extend([name.clone(), value.clone()]);
        }
        join(&fields)
    }

    fn from_line(line: &str) -> Option<(String, Request)> {
        let fields = split(line);
        let [id, degrees, digits, text, variables @ ..] = &fields[..] else { return None };
        Some((
            id.clone(),
            Request {
                text: text.clone(),
                degrees: degrees == "1",
                digits: digits.parse().ok()?,
                variables: variables
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|v| (v[0].clone(), v[1].clone()))
                    .collect(),
            },
        ))
    }
}

/// A line to show: its label, markup, and text to copy
pub type Row = [String; 3];

#[derive(Default)]
pub struct Reply {
    pub formula: String,
    pub lines: Vec<Row>,
    pub rows: Vec<Row>,
    pub notes: Vec<String>,
    /// The name that the number was given
    pub name: String,
    /// The number, as text. Empty if it isn't one
    pub value: String,
}

/// What there is to show, or why there is nothing, and where in the formula
pub type Answer = Result<Reply, (String, Option<usize>)>;

fn write_answer(id: &str, answer: Answer) -> String {
    let mut fields = vec![id.to_string()];
    match answer {
        Err((text, place)) => {
            fields.push("error".into());
            fields.push(text);
            fields.push(place.map(|p| p.to_string()).unwrap_or_default());
        }
        Ok(r) => {
            fields.extend(["ok".into(), r.formula, r.name, r.value]);
            for rows in [r.lines, r.rows] {
                fields.push(rows.len().to_string());
                fields.extend(rows.into_iter().flatten());
            }
            fields.extend(r.notes);
        }
    }
    join(&fields)
}

pub fn read_answer(line: &str) -> Option<(u64, Answer)> {
    let mut fields = split(line).into_iter();
    let id = fields.next()?.parse().ok()?;
    if fields.next()? == "error" {
        return Some((id, Err((fields.next()?, fields.next()?.parse().ok()))));
    }
    let (formula, name, value) = (fields.next()?, fields.next()?, fields.next()?);
    let mut rows = [vec![], vec![]];
    for rows in &mut rows {
        for _ in 0..fields.next()?.parse::<usize>().ok()? {
            rows.push([fields.next()?, fields.next()?, fields.next()?]);
        }
    }
    let [lines, rows] = rows;
    Some((id, Ok(Reply { formula, lines, rows, notes: fields.collect(), name, value })))
}

// ---- calculating

pub struct Worked {
    pub formula: Vec<show::Piece>,
    pub name: String,
    pub value: Value,
    pub shown: Shown,
}

pub fn work(
    text: &str,
    degrees: bool,
    digits: usize,
    variables: HashMap<String, Num>,
) -> R<Worked> {
    let mut ctx = Context { variables, degrees, ..Default::default() };
    let (node, value) = evaluate(text, &mut ctx)?;
    let formula = show::tree(&node);
    let (name, inside) = match node {
        Node::Set(name, a) => (name, show::tree(&a)),
        _ => (String::new(), formula.clone()),
    };
    let mut shown = show::describe(&value, digits, &plain(&inside).replace(' ', ""))?;
    shown.notes.splice(0..0, ctx.notes);
    Ok(Worked { formula, name, value, shown })
}

fn answer(request: &Request) -> Answer {
    let variables = request
        .variables
        .iter()
        .filter_map(|(name, value)| Some((name.clone(), from_text(value)?)))
        .collect();
    let worked = catch_unwind(AssertUnwindSafe(|| {
        work(&request.text, request.degrees, request.digits, variables)
    }))
    .unwrap_or_else(|_| {
        Err(Fail::Calc("The calculator has a bug here: please report this formula".into(), None))
    })
    .map_err(|why| (why.to_string(), why.place()))?;
    let row = |l: show::Line| [l.label, markup(&l.pieces), l.copy];
    let value = match worked.value {
        Value::Num(n) | Value::Factors(n, ..) => Some(n),
        Value::Based(n, _) => integer(n).ok(),
        Value::Bool(_) | Value::Infinity => None,
    };
    Ok(Reply {
        formula: markup(&worked.formula),
        lines: worked.shown.lines.into_iter().map(row).collect(),
        rows: worked.shown.rows.into_iter().map(row).collect(),
        notes: worked.shown.notes,
        name: worked.name,
        value: value.map(|n| to_text(&n)).unwrap_or_default(),
    })
}

/// Runs f where calculations have the room that they need
pub fn with_room<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let limit = libc::rlimit { rlim_cur: MEMORY, rlim_max: MEMORY };
    // SAFETY: only passes a valid struct
    unsafe { libc::setrlimit(libc::RLIMIT_AS, &raw const limit) };
    let thread = std::thread::Builder::new().stack_size(STACK).spawn(|| {
        interval::init();
        f()
    });
    thread.ok()?.join().ok()
}

pub fn run() {
    // it ends with the window, also in the middle of a calculation
    // SAFETY: only sets which signal that is
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) };
    with_room(|| {
        let mut out = std::io::stdout();
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Some((id, request)) = Request::from_line(&line) else { continue };
            let reply = write_answer(&id, answer(&request));
            if out.write_all(reply.as_bytes()).and_then(|()| out.flush()).is_err() {
                break;
            }
        }
    });
}
