// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! From values and trees to text.
//!
//! Formatted text is a list of pieces. It becomes markup for the window with
//! markup(), and text that the calculator can read back with plain().

use crate::evaluate::{DOUBLE, Value, nearest_float, series_parts, ten_to};
use crate::exact::{self as x, Atom, Mono, Num, common_part, integer, num, rational};
use crate::factor::factorize;
use crate::fail::{Fail, R, fail};
use crate::interval::{self as iv, Decimal};
use crate::parse::Node;
use rug::ops::Pow;
use rug::{Integer, Rational};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    /// Raised
    Sup(Vec<Piece>),
    /// Lowered
    Sub(Vec<Piece>),
    /// With a line over it, like a repeating decimal
    Over(Vec<Piece>),
}

type Pieces = Vec<Piece>;

use Piece::{Over, Sub, Sup, Text};

const GROUP: char = '\u{202f}';
/// Between digits that a line may break at
const BREAKING: char = '\u{2009}';
const MINUS: &str = "−";
/// The longest exact form that is still easier to read than digits
const EXACT_LENGTH: usize = 70;
/// Integers up to this many digits are shown whole
const WHOLE_DIGITS: usize = 50;
/// A character of no width, at which a line doesn't break
pub const JOINER: char = '\u{2060}';
pub const ALL_DIGITS: usize = 3000;
/// The row with all digits of a whole number, or with its ends if they're more
pub const IN_FULL: &str = "In full";
/// The note on whole numbers that aren't written out
pub const GOES_ON: &str = "Calculations go on with the exact value";

fn t(text: impl Into<String>) -> Piece {
    Text(text.into())
}

fn one(text: impl Into<String>) -> Pieces {
    vec![t(text)]
}

fn in_parentheses(inside: Pieces) -> Pieces {
    let mut out = one("(");
    out.extend(inside);
    out.push(t(")"));
    out
}

pub fn markup(pieces: &[Piece]) -> String {
    markup_at(pieces, 0)
}

fn markup_at(pieces: &[Piece], level: u32) -> String {
    let mut out = String::new();
    for p in pieces {
        out += &match p {
            Text(s) => s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"),
            Over(p) => format!("<span overline=\"single\">{}</span>", markup_at(p, level)),
            // <sup> would make a tower's upper floors too small to read
            Sup(p) if level > 0 => {
                // Pango raises what comes after two floors that end together,
                // so a character of no width comes between their ends
                let floor = markup_at(p, level + 1);
                format!("<span baseline_shift=\"superscript\">{floor}</span>{JOINER}")
            }
            Sup(p) => format!("<sup>{}</sup>", markup_at(p, level + 1)),
            Sub(p) => format!("<sub>{}</sub>", markup_at(p, level + 1)),
        };
    }
    out
}

pub fn plain(pieces: &[Piece]) -> String {
    let mut out = String::new();
    for p in pieces {
        match p {
            Text(s) => out += s,
            Sup(p) => {
                let inside = plain(p);
                let simple = |extra| inside.chars().all(|c| c.is_alphanumeric() || c == extra);
                if simple('.') || simple('^') {
                    out += &format!("^{inside}");
                } else {
                    out += &format!("^({inside})");
                }
            }
            Sub(p) => out += &format!("_{}", plain(p)),
            Over(p) => out += &format!("({})", plain(p)),
        }
    }
    out.replace([GROUP, JOINER], "").replace(MINUS, "-")
}

/// Digits in groups, from the right
fn group(digits: &str, size: usize) -> String {
    if digits.len() <= size + 1 {
        return digits.into();
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(size) {
            out.push(GROUP);
        }
        out.push(c);
    }
    out
}

fn minus(negative: bool) -> &'static str {
    if negative { MINUS } else { "" }
}

fn whole(n: &Integer) -> String {
    format!("{}{}", minus(*n < 0), group(&n.clone().abs().to_string(), 3))
}

// ---- digits

/// A number of a few digits, in scientific notation if that's shorter
fn scientific(d: &Decimal, digits: usize) -> Pieces {
    let text = d.digits.trim_end_matches('0');
    let text = if text.is_empty() { "0" } else { text };
    let sign = minus(d.negative);
    // written out only if none of its zeros stand for unknown digits
    if -7 < d.exp && d.exp < digits as i64 {
        if d.exp < 0 {
            return one(format!("{sign}0.{}{text}", "0".repeat((-d.exp - 1) as usize)));
        }
        let before = d.exp as usize + 1;
        let (before, after) = if text.len() > before {
            (text[..before].to_string(), format!(".{}", &text[before..]))
        } else {
            (format!("{text:0<before$}"), String::new())
        };
        return one(format!("{sign}{}{after}", group(&before, 3)));
    }
    let times = match text.split_at(1) {
        ("1", "") => String::new(),
        (first, "") => format!("{first}×"),
        (first, rest) => format!("{first}.{rest}×"),
    };
    let e = Integer::from(d.exp);
    vec![t(format!("{sign}{times}10")), Sup(one(whole(&e)))]
}

/// The first digits of v, which are right but for the rounding of the last.
/// Of a number that is too large for that, those of its logarithm
fn approximate(v: &Num, digits: usize) -> R<Pieces> {
    if let Some(r) = v.rat() {
        return Ok(scientific(&iv::decimal_of(&r, digits), digits));
    }
    let mut prec = digits as u32 + 10;
    loop {
        if prec >= 2 * x::MAX_PREC {
            for (a, _) in v.terms().keys().flatten() {
                if matches!(a, Atom::Sin(_) | Atom::Cos(_)) {
                    x::atom_sign(a)?; // says so if it can't be worked out
                }
            }
            if digits > 5 {
                return approximate(v, digits / 2);
            }
            return fail(format!("Can't tell this from 0: it is less than 10^-{}", x::MAX_PREC));
        }
        match x::interval(v, prec) {
            Err(Fail::Huge) => break,
            Err(Fail::Vague) => (),
            Err(other) => return Err(other),
            Ok(a) if iv::is_tiny(&a) && !v.is_zero() => break,
            Ok(a) => {
                if let Some(d) = iv::decimal(&a, digits)? {
                    return Ok(scientific(&d, digits));
                }
            }
        }
        prec *= 2;
    }
    let s = x::sign(v)?;
    let v = if v.terms().len() > 1 { Num::from_terms([x::biggest(v)?].into()) } else { v.clone() };
    let size = x::ln_size(&v)?.div(&x::ln(&num(10))?)?;
    Ok(vec![t(format!("{}10", minus(s < 0))), Sup(approximate(&size, digits.min(12))?)])
}

/// A fraction's decimals if they end or repeat soon, and whether they repeat
fn expansion(r: &Rational, digits: u32) -> Option<(Pieces, bool)> {
    let mut d = r.denom().clone();
    let twos = d.remove_factor_mut(&Integer::from(2));
    let fives = d.remove_factor_mut(&Integer::from(5));
    let before = twos.max(fives);
    let mut period = 0;
    if d > 1 {
        let start = Integer::from(10) % &d;
        let mut power = start;
        period = 1;
        while power != 1 {
            power = power * 10 % &d;
            period += 1;
            if period + before > digits {
                return None;
            }
        }
    }
    let (whole, rest) = r.numer().clone().abs().div_rem(r.denom().clone());
    if before + period > digits || whole >= ten_to(WHOLE_DIGITS as u32) {
        return None;
    }
    let text = (rest * ten_to(before + period) / r.denom()).to_string();
    let text = format!("{text:0>0$}", (before + period) as usize);
    let (before, repeated) = text.split_at(before as usize);
    let whole = group(&whole.to_string(), 3);
    let mut out = one(format!("{}{whole}.{before}", minus(*r < 0)));
    if period > 0 {
        out.push(Over(one(repeated)));
    }
    Some((out, period > 0))
}

// ---- exact forms

/// n's digits, or n as a power, which is what it often came from
fn short_integer(n: &Integer) -> R<Pieces> {
    if n.significant_bits() < 81 {
        let text = n.to_string();
        if text.len() <= 24 {
            return Ok(one(text));
        }
    }
    if n.significant_bits() < 200_000 {
        let (factors, complete) = factorize(n, 1000);
        let k = factors.values().fold(0, |a, b| Integer::from(a).gcd_u(*b).to_u32().unwrap_or(0));
        if complete && k > 1 {
            let mut base = Integer::from(1);
            for (p, e) in &factors {
                if p.significant_bits() * (e / k) > 100 {
                    return Err(Fail::TooLong);
                }
                base *= Integer::from(p.pow(e / k));
            }
            if base < 1_000_000_000_000u64 {
                return Ok(vec![t(base.to_string()), Sup(short_integer(&k.into())?)]);
            }
        }
    }
    Err(Fail::TooLong)
}

/// r/unit as a small integer, for a unit from common_part
fn times(r: &Rational, unit: &Rational) -> i32 {
    Rational::from(r / unit).numer().to_i32().unwrap_or(i32::MAX)
}

fn weight(k: i32, n: &Integer) -> u64 {
    u64::from(k.unsigned_abs()) * u64::from(n.significant_bits())
}

/// c·m·ln(log)
struct Part {
    c: Rational,
    m: Mono,
    log: Option<Rational>,
}

/// Terms like 2·ln 2 + ln 5 as one ln 20
fn merge_logs(v: &Num) -> Vec<Part> {
    let mut groups: BTreeMap<Mono, BTreeMap<Integer, Rational>> = BTreeMap::new();
    let mut out = vec![];
    let one = num(1);
    for (m, c) in v.terms() {
        let mut logs = m.iter().enumerate().filter_map(|(i, (a, e))| match a {
            Atom::LnAtom(a) if *e == one => match &**a {
                Atom::Int(p) => Some((i, p.clone())),
                _ => None,
            },
            _ => None,
        });
        if let (Some((i, p)), None) = (logs.next(), logs.next()) {
            let mut rest = m.clone();
            rest.remove(i);
            groups.entry(rest).or_default().insert(p, c.clone());
        } else {
            out.push(Part { c: c.clone(), m: m.clone(), log: None });
        }
    }
    for (rest, logs) in groups {
        let mut common = common_part(logs.values());
        let ks: Vec<(&Integer, i32)> = logs.iter().map(|(p, c)| (p, times(c, &common))).collect();
        if ks.iter().map(|(p, k)| weight(*k, p)).sum::<u64>() < 60 {
            let mut value = Rational::from(1);
            for (p, k) in ks {
                value *= Rational::from(p).pow(k);
            }
            if value < 1 {
                value = value.recip();
                common = -common;
            }
            out.push(Part { c: common, m: rest, log: Some(value) });
        } else {
            for (p, c) in logs {
                let mut m = rest.clone();
                m.push((Atom::LnAtom(Atom::Int(p).into()), one.clone()));
                m.sort();
                out.push(Part { c, m, log: None });
            }
        }
    }
    out
}

/// The integer atoms' powers, grouped: 2^(1/2)·3^(1/2) is 6^(1/2)
fn roots(m: &Mono) -> R<Vec<(Integer, Num)>> {
    let mut out: BTreeMap<Num, Integer> = BTreeMap::new();
    let mut put = |e: Num, n: Integer| *out.entry(e).or_insert_with(|| 1.into()) *= n;
    let mut plain: Vec<(&Integer, Rational)> = vec![];
    for (a, e) in m {
        if let Atom::Int(n) = a {
            match e.rat() {
                Some(r) => plain.push((n, r)),
                None => put(e.clone(), n.clone()),
            }
        }
    }
    for positive in [true, false] {
        let part: Vec<_> = plain.iter().filter(|(_, e)| (*e > 0) == positive).collect();
        let common = common_part(part.iter().map(|(_, e)| e));
        let ks: Vec<_> =
            part.iter().map(|(n, e)| (*n, times(e, &common).saturating_abs())).collect();
        if part.iter().any(|(_, e)| e.denom() == common.denom())
            && ks.iter().map(|(n, k)| weight(*k, n)).sum::<u64>() < 40
        {
            let e = rational(if positive { common } else { -common })?;
            for (n, k) in ks {
                put(e.clone(), Integer::from(n.pow(k as u32)));
            }
        } else {
            for (n, e) in part {
                put(rational(e.clone())?, (*n).clone());
            }
        }
    }
    let mut out: Vec<_> = out.into_iter().map(|(e, n)| (n, e)).collect();
    out.sort();
    Ok(out)
}

/// base^e
fn raise(base: Pieces, e: &Num, atomic: bool) -> R<Pieces> {
    let grouped = |base: Pieces| if atomic { base } else { in_parentheses(base) };
    if e.is(1) {
        return Ok(grouped(base));
    }
    let r = e.rat();
    for (n, sign) in [(2, "√"), (3, "∛")] {
        if r == Some(Rational::from((1, n))) {
            let simple = matches!(&base[..], [Text(s)] if s.starts_with(char::is_alphanumeric));
            let mut out = one(sign);
            out.extend(if simple { base } else { in_parentheses(base) });
            return Ok(out);
        }
    }
    let mut out = grouped(base);
    out.push(Sup(form(e)?));
    Ok(out)
}

fn log_argument(value: &Rational) -> R<Pieces> {
    let mut out = short_integer(value.numer())?;
    if *value.denom() != 1 {
        out.push(t("/"));
        out.extend(short_integer(value.denom())?);
    }
    Ok(out)
}

fn called(name: &str, inside: Pieces) -> Pieces {
    let mut out = one(name);
    out.extend(in_parentheses(inside));
    out
}

/// |c|·m·ln(log), over what it's divided by
fn term_form(part: &Part, shared: &Integer) -> R<Pieces> {
    let c = Rational::from(&part.c * shared).abs();
    let (mut over, mut under) = (vec![], vec![]);
    let mut put = |base: Pieces, e: &Num, atomic: bool| -> R<()> {
        if e.rat().is_some_and(|r| r < 0) {
            under.push(raise(base, &e.neg(), atomic)?);
        } else {
            over.push(raise(base, e, atomic)?);
        }
        Ok(())
    };
    for (base, e) in roots(&part.m)? {
        put(short_integer(&base)?, &e, true)?;
    }
    let mut log = match &part.log {
        Some(log) => Some(log_argument(log)?),
        None => None,
    };
    let mut based_logs = vec![];
    for (a, e) in &part.m {
        // ln 5/ln 2 is log2 5
        let base = match a {
            Atom::LnAtom(a) => match &**a {
                Atom::Int(n) => Some(n.clone()),
                _ => None,
            },
            Atom::Sum(x) => log_of_integer(x),
            _ => None,
        };
        if let Some(base) = base
            && e.is(-1)
            && let Some(inside) = log.take()
        {
            let mut out = vec![t("log"), Sub(one(base.to_string()))];
            out.extend(in_parentheses(inside));
            based_logs.push(out);
            continue;
        }
        match a {
            Atom::Int(_) => (),
            Atom::Pi => put(one("π"), e, true)?,
            Atom::E => put(one("e"), e, true)?,
            Atom::Sum(x) => put(form(x)?, e, false)?,
            Atom::Fact(n) => {
                let n = form(n)?;
                let simple = matches!(&n[..], [Text(s)] if s.bytes().all(|b| b.is_ascii_digit()));
                let mut out = if simple { n } else { in_parentheses(n) };
                out.push(t("!"));
                put(out, e, e.is(1) || e.is(-1))?;
            }
            Atom::LnAtom(a) => {
                let inside = match &**a {
                    Atom::Int(n) => short_integer(n)?,
                    a => form(&x::atom(a.clone()))?,
                };
                put(called("ln", inside), e, true)?;
            }
            Atom::Ln(x) => put(called("ln", form(x)?), e, true)?,
            Atom::Sin(x) => put(called("sin", form(x)?), e, true)?,
            Atom::Cos(x) => put(called("cos", form(x)?), e, true)?,
            Atom::Asin(x) => put(called("asin", form(x)?), e, true)?,
            Atom::Atan(x) => put(called("atan", form(x)?), e, true)?,
        }
    }
    over.extend(based_logs);
    over.extend(log.map(|inside| called("ln", inside)));
    if *c.numer() != 1 || over.is_empty() {
        over.insert(0, short_integer(c.numer())?);
    }
    if *c.denom() != 1 {
        under.insert(0, short_integer(c.denom())?);
    }
    let mut out = product(over);
    if !under.is_empty() {
        out.push(t("/"));
        let several = under.len() > 1;
        let bottom = product(under);
        out.extend(if several { in_parentheses(bottom) } else { bottom });
    }
    Ok(out)
}

/// n if v is ln n
fn log_of_integer(v: &Num) -> Option<Integer> {
    match &merge_logs(v)[..] {
        [Part { c, m, log: Some(log) }] if *c == 1 && m.is_empty() && *log.denom() == 1 => {
            Some(log.numer().clone())
        }
        _ => None,
    }
}

fn product(parts: Vec<Pieces>) -> Pieces {
    let mut out: Pieces = vec![];
    let mut after_digits = false;
    for (i, p) in parts.into_iter().enumerate() {
        // 2√3 and 5π, but 2·3^x and π·√2
        let joins = matches!(p.first(), Some(Text(s)) if s.starts_with(['√', '∛', 'π', 'e']));
        if i > 0 && !(after_digits && joins) {
            out.push(t("·"));
        }
        after_digits = matches!(&p[..], [Text(s)] if s.bytes().all(|b| b.is_ascii_digit()));
        out.extend(p);
    }
    out
}

/// The exact form. Fails as TooLong
fn form(v: &Num) -> R<Pieces> {
    if v.is_zero() {
        return Ok(one("0"));
    }
    if v.terms().len() > 12 {
        return Err(Fail::TooLong);
    }
    let mut parts = merge_logs(v);
    // (a + b)/2 rather than a/2 + b/2
    let mut shared = Integer::from(1);
    if parts.len() > 1 {
        for part in &parts {
            shared.lcm_mut(part.c.denom());
        }
    }
    // positive terms come first, and plain numbers last
    parts.sort_by_key(|p| (p.c < 0, p.m.is_empty() && p.log.is_none(), p.m.clone()));
    let mut out = vec![];
    for (i, part) in parts.iter().enumerate() {
        let negative = part.c < 0;
        if i > 0 {
            out.push(t(format!(" {} ", if negative { MINUS } else { "+" })));
        } else if negative {
            out.push(t(MINUS));
        }
        out.extend(term_form(part, &shared)?);
    }
    if shared > 1 {
        out = in_parentheses(out);
        out.push(t("/"));
        out.extend(short_integer(&shared)?);
    }
    if plain(&out).chars().count() > 4 * EXACT_LENGTH {
        return Err(Fail::TooLong);
    }
    Ok(out)
}

/// The exact form if it's short enough to be read
pub fn exact(v: &Num) -> Option<Pieces> {
    form(v).ok().filter(|out| plain(out).chars().count() <= EXACT_LENGTH)
}

// ---- the input, as it was understood

/// How tightly an operator binds, times 10
fn binding(node: &Node) -> u32 {
    match node {
        Node::Bin(op, ..) => match *op {
            "|" => 10,
            "xor" => 20,
            "&" => 30,
            "<<" | ">>" => 40,
            "+" | "-" => 50,
            "*" | "/" | "//" | "mod" => 60,
            "^" => 80,
            _ => 0,
        },
        Node::Neg(_) => 70,
        Node::Num(_, _, e) if *e != 0 => 60,
        Node::Post(..) => 90,
        Node::Call(name, _) if matches!(name.as_str(), "sum" | "prod") => 55,
        _ => 100,
    }
}

fn pretty_name(name: &str) -> &str {
    match name {
        "pi" => "π",
        "tau" => "τ",
        "inf" => "∞",
        "phi" => "φ",
        name => name,
    }
}

/// The formula, with the parentheses that it needs
pub fn tree(node: &Node) -> Pieces {
    let inside = |a: &Node, least: u32| {
        let out = tree(a);
        if binding(a) < least { in_parentheses(out) } else { out }
    };
    match node {
        Node::Num(text, _, e) => {
            let low = text.to_lowercase();
            if low.starts_with("0x") || low.starts_with("0b") || low.starts_with("0o") {
                return one(text);
            }
            let low = low.replace('_', "");
            let mantissa = low.split('e').next().unwrap_or("");
            let (before, rest) = mantissa.split_once('.').unwrap_or((mantissa, ""));
            let before = if before.is_empty() { "0" } else { before };
            let dot = if rest.is_empty() { "" } else { "." };
            let mut out = one(format!("{}{dot}{rest}", group(before, 3)));
            if *e != 0 {
                out.extend([t("×10"), Sup(one(whole(e)))]);
            }
            out
        }
        Node::Name(name) => one(pretty_name(name)),
        Node::Set(name, a) => {
            let mut out = one(format!("{name} = "));
            out.extend(tree(a));
            out
        }
        Node::Neg(a) => {
            let mut out = one(MINUS);
            out.extend(inside(a, 70));
            out
        }
        Node::Post(sign, a) => {
            let mut out = inside(a, 90);
            out.push(t(*sign));
            out
        }
        Node::Bin("^", a, b) => {
            let mut out = inside(a, 90);
            out.push(Sup(tree(b)));
            out
        }
        Node::Bin(op, a, b) => {
            // a/b/c is (a/b)/c, and a minus on the right gets parentheses
            let level = binding(node);
            let negative = |a: &Node| matches!(a, Node::Neg(_));
            let word = matches!(*op, "mod" | "//");
            let mut out = inside(a, if word && negative(a) { 75 } else { level });
            let right = inside(b, if negative(b) { 75 } else { level + 1 });
            let sign = match *op {
                "*" => {
                    let number = matches!(&**a, Node::Num(_, _, e) if *e == 0);
                    let named = matches!(&**b, Node::Name(_) | Node::Call(..));
                    let text = plain(&right);
                    if number && named && text.starts_with(char::is_alphabetic) {
                        let long = text.chars().count() > 1;
                        if long { "\u{200a}".into() } else { String::new() }
                    } else {
                        "·".into()
                    }
                }
                "/" => "/".into(),
                "-" => format!(" {MINUS} "),
                "==" => " = ".into(),
                "!=" => " ≠ ".into(),
                "<=" => " ≤ ".into(),
                ">=" => " ≥ ".into(),
                "&" => " and ".into(),
                "|" => " or ".into(),
                op => format!(" {op} "),
            };
            out.push(t(sign));
            out.extend(right);
            out
        }
        Node::Call(name, args) => call_tree(name, args),
    }
}

fn call_tree(name: &str, args: &[Node]) -> Pieces {
    match (name, args) {
        ("sum" | "prod", args) => {
            if let Some((k, start, end, body)) = series_parts(args) {
                let mut bounds = one(format!("{}=", pretty_name(k)));
                bounds.extend(tree(start));
                bounds.push(t(" … "));
                bounds.extend(tree(end));
                let mut out = vec![t(if name == "sum" { "Σ" } else { "Π" }), Sub(bounds), t(" ")];
                let what = tree(body);
                out.extend(if binding(body) < 55 { in_parentheses(what) } else { what });
                return out;
            }
        }
        ("sqrt" | "cbrt", [a]) => {
            let simple = match a {
                Node::Name(_) => true,
                Node::Num(_, _, e) => *e == 0,
                _ => false,
            };
            let mut out = one(if name == "sqrt" { "√" } else { "∛" });
            out.extend(if simple { tree(a) } else { in_parentheses(tree(a)) });
            return out;
        }
        ("exp", [a]) => return vec![t("e"), Sup(tree(a))],
        ("log" | "lg", [a, rest @ ..]) => {
            let base = match rest {
                [base, ..] => tree(base),
                [] => one(if name == "lg" { "2" } else { "10" }),
            };
            let mut out = vec![t("log"), Sub(base)];
            out.extend(in_parentheses(tree(a)));
            return out;
        }
        _ => (),
    }
    let mut inside = vec![];
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            inside.push(t(", "));
        }
        inside.extend(tree(a));
    }
    called(pretty_name(name), inside)
}

// ---- results

fn to_base(n: &Integer, base: i32) -> String {
    n.clone().abs().to_string_radix(base).to_uppercase()
}

/// n in a base: its pieces, and the text to copy
fn based(n: &Integer, base: i32) -> (Pieces, String) {
    let text = to_base(n, base);
    let sign = if *n < 0 { "-" } else { "" };
    let shown = minus(*n < 0);
    let prefix = match base {
        2 => "0b",
        8 => "0o",
        16 => "0x",
        _ => {
            let pieces = vec![t(format!("{shown}{text}")), Sub(one(base.to_string()))];
            return (pieces, format!("{sign}{text}"));
        }
    };
    let grouped = group(&text, if base == 8 { 3 } else { 4 });
    (one(format!("{shown}{prefix}{grouped}")), format!("{sign}{prefix}{text}"))
}

fn factors_form(negative: bool, factors: &BTreeMap<Integer, Num>) -> R<Pieces> {
    let mut out = if negative { one(MINUS) } else { vec![] };
    for (i, (p, k)) in factors.iter().enumerate() {
        if i > 0 {
            out.push(t(" · "));
        }
        let mut text = p.to_string();
        if text.len() > 400 {
            text = format!("{}…{}", &text[..10], &text[text.len() - 10..]);
        }
        out.push(t(text));
        if !k.is(1) {
            out.push(Sup(match exact(k) {
                Some(k) => k,
                None => approximate(k, 6)?,
            }));
        }
    }
    if factors.is_empty() {
        out.push(t("1"));
    }
    Ok(out)
}

pub struct Line {
    /// "=" or "≈" before a line, or what a row is about
    pub label: String,
    pub pieces: Pieces,
    /// The text to copy
    pub copy: String,
}

/// What the window shows
#[derive(Default)]
pub struct Shown {
    pub lines: Vec<Line>,
    pub rows: Vec<Line>,
    pub notes: Vec<String>,
}

fn line(label: &str, pieces: Pieces) -> Line {
    let copy = plain(&pieces);
    Line { label: label.into(), pieces, copy }
}

fn copied(label: &str, pieces: Pieces, copy: String) -> Line {
    Line { label: label.into(), pieces, copy }
}

/// What to show of a value. The formula is what was typed: an exact form that
/// only repeats it is left out
pub fn describe(value: &Value, digits: usize, formula: &str) -> R<Shown> {
    let mut out = Shown::default();
    match value {
        Value::Bool(b) => out.lines.push(line("", one(if *b { "True" } else { "False" }))),
        Value::Infinity => out.lines.push(line("", one("∞"))),
        Value::Factors(n, factors, complete) => {
            out.lines.push(line("=", factors_form(x::sign(n)? < 0, factors)?));
            if *complete && factors.len() == 1 && factors.values().all(|k| k.is(1)) {
                out.notes.push("It's a prime".into());
            }
            if !complete {
                out.notes.push(
                    "Not all of the factors are primes: the largest is too hard to factor".into(),
                );
            }
        }
        Value::Based(n, base) => {
            let (mut pieces, copy) = based(n, *base);
            if copy.len() > ALL_DIGITS {
                pieces = one(format!("{}…{}", &copy[..20], &copy[copy.len() - 20..]));
            }
            out.lines.push(copied("=", pieces, copy));
            out.rows.push(line(
                "Decimal",
                if n.significant_bits() < 200 {
                    one(whole(n))
                } else {
                    approximate(&integer(n.clone())?, digits)?
                },
            ));
        }
        Value::Num(v) => {
            if let Some(n) = v.int() {
                describe_integer(&mut out, v, &n, digits)?;
            } else if let Some(r) = v.rat() {
                describe_fraction(&mut out, v, &r, digits)?;
            } else {
                describe_real(&mut out, v, digits, formula)?;
            }
        }
    }
    Ok(out)
}

fn describe_integer(out: &mut Shown, v: &Num, n: &Integer, digits: usize) -> R<()> {
    let text = n.clone().abs().to_string();
    let sign = minus(*n < 0);
    if text.len() <= WHOLE_DIGITS {
        out.lines.push(line("=", one(whole(n))));
    } else {
        let all_shown = text.trim_end_matches('0').len() <= digits;
        let relation = if all_shown { "=" } else { "≈" };
        out.lines.push(copied(relation, approximate(v, digits)?, n.to_string()));
        out.rows.push(line("Digits", one(whole(&text.len().into()))));
        let full = if text.len() <= ALL_DIGITS {
            format!("{sign}{}", group(&text, 3).replace(GROUP, &BREAKING.to_string()))
        } else {
            let (start, end) = (&text[..12], &text[text.len() - 12..]);
            format!("{sign}{} … {}", group(start, 3), group(end, 3))
        };
        out.rows.push(copied(IN_FULL, one(full), n.to_string()));
    }
    let size = n.significant_bits();
    if *n < 0 {
        // two's complement, in the smallest type that holds it
        let low = Integer::from(-n) - 1u32;
        if let Some(bits) =
            [8u32, 16, 32, 64, 128].into_iter().find(|b| low.significant_bits() < *b)
        {
            let held = Integer::from(1) << bits;
            let held = held + n;
            let hex = to_base(&held, 16);
            let hex = format!("0x{}", group(&format!("{hex:0>0$}", bits as usize / 4), 4));
            out.rows.push(line(&format!("Hex, {bits} bits"), one(hex)));
            if bits <= 64 {
                let bin = to_base(&held, 2);
                let bin = format!("0b{}", group(&format!("{bin:0>0$}", bits as usize), 4));
                out.rows.push(line(&format!("Bin, {bits} bits"), one(bin)));
            }
        }
    } else if *n > 7 {
        for (label, base, most) in [("Hex", 16, 512), ("Bin", 2, 64), ("Oct", 8, 64)] {
            if size <= most {
                let (pieces, copy) = based(n, base);
                out.rows.push(copied(label, pieces, copy));
            }
        }
    }
    if *n > 3 && size <= 200 {
        let (factors, complete) = factorize(n, 20_000);
        if complete && factors.contains_key(n) {
            out.rows.push(line("Factors", one("a prime")));
        } else if complete {
            let factors = factors.into_iter().map(|(p, k)| (p, num(k.into()))).collect();
            out.rows.push(line("Factors", factors_form(false, &factors)?));
        }
    }
    if size > 53 {
        double_row(out, v)?;
    }
    Ok(())
}

fn describe_fraction(out: &mut Shown, v: &Num, r: &Rational, digits: usize) -> R<()> {
    let form = exact(v);
    match expansion(r, 40) {
        Some((decimals, true)) => {
            let near = approximate(v, digits)?;
            out.lines.push(line("=", form.clone().unwrap_or_else(|| near.clone())));
            out.lines.push(copied("=", decimals, plain(&near)));
        }
        Some((decimals, false)) => {
            out.lines.push(line("=", decimals));
            out.rows.extend(form.clone().map(|form| line("Fraction", form)));
        }
        None => {
            out.lines.extend(form.clone().map(|form| line("=", form)));
            out.lines.push(line("≈", approximate(v, digits)?));
        }
    }
    if r.clone().abs() > 1 && form.is_some() {
        let (n, rest) = r.numer().clone().abs().div_rem(r.denom().clone());
        let mixed = format!("{} + {rest}/{}", whole(&n), r.denom());
        out.rows.push(line("Mixed", one(if *r < 0 { format!("{MINUS}({mixed})") } else { mixed })));
    }
    double_row(out, v)
}

fn describe_real(out: &mut Shown, v: &Num, digits: usize, formula: &str) -> R<()> {
    let form = exact(v);
    if let Some(form) = &form
        && plain(form).replace(' ', "") != formula
    {
        out.lines.push(line("=", form.clone()));
    }
    match approximate(v, digits) {
        Ok(near) => out.lines.push(line("≈", near)),
        Err(why) if why.is_final() => {
            let Some(form) = form else { return Err(why) };
            out.lines = vec![line("=", form)];
            out.notes.push(why.to_string());
            return Ok(());
        }
        Err(why) => return Err(why),
    }
    if x::is_whole(v) {
        if let Some(count) = digit_count(v)? {
            let pieces = match count.int() {
                Some(n) => Some(one(whole(&n))),
                None => exact(&count),
            };
            out.rows.extend(pieces.map(|p| line("Digits", p)));
        }
        if x::sign(v)? > 0
            && let Ok(last) = x::residue(v, &ten_to(12))
        {
            out.rows.push(line("Ends in", one(format!("…{:0>12}", last.to_string()))));
        }
        out.notes.push(GOES_ON.into());
    }
    double_row(out, v)
}

/// How many digits a whole number has, or None if unsure
fn digit_count(v: &Num) -> R<Option<Num>> {
    let v = if x::sign(v)? < 0 { v.neg() } else { v.clone() };
    if v.terms().len() == 1
        && let Ok(power) = x::ln(&v).and_then(|a| a.div(&x::ln(&num(10))?))
        && x::is_whole(&power)
    {
        // a power of 10, in which 9.999… wouldn't come to an end
        return Ok(Some(power.add(&num(1))?));
    }
    for prec in [40, 80, 160, 320, 640] {
        let logs = x::ln_interval(&v, prec)
            .and_then(|a| iv::mul(&a, &iv::inv(&x::ln_interval(&num(10), prec)?, prec)?, prec));
        let Ok(a) = logs else { return Ok(None) };
        let (Some(low), Some(high)) = (iv::floor(&a.0, 340), iv::floor(&a.1, 340)) else {
            return Ok(None);
        };
        if low == high {
            return integer(low + 1u32).map(Some);
        }
    }
    Ok(None)
}

/// What a program would get in a double
fn double_row(out: &mut Shown, v: &Num) -> R<()> {
    let near = match nearest_float(v, &DOUBLE) {
        Err(why) if why.is_final() => return Ok(()),
        near => near?,
    };
    let Some((value, raw)) = near else {
        out.rows.push(line("Double", one("overflows: the largest is 1.797…×10³⁰⁸")));
        return Ok(());
    };
    if value == 0 {
        out.rows.push(line("Double", one("underflows to 0")));
        return Ok(());
    }
    let bits = format!("0x{raw:016X}");
    if v.rat().as_ref() == Some(&value) {
        out.rows.push(copied("Double", one(format!("exact, {bits}")), bits));
        return Ok(());
    }
    let mut pieces = scientific(&iv::decimal_of(&value, 25), 25);
    pieces.push(t(format!("  {bits}")));
    out.rows.push(copied("Double", pieces, format!("{:?}", f64::from_bits(raw))));
    Ok(())
}
