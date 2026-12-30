// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! From a tree to a value: the calculator's functions.

use crate::exact::{self as x, Num, integer, num, rational};
use crate::factor::{self, MANY_TRIES, factorize, small_primes};
use crate::fail::{Fail, R, fail};
use crate::interval as iv;
use crate::parse::{Node, parse};
use rug::ops::Pow;
use rug::{Integer, Rational};
use std::collections::{BTreeMap, HashMap};

/// The most terms of a sum that are added one by one
const MAX_STEPS: u32 = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(Num),
    Bool(bool),
    Infinity,
    /// A number as a product: {factor: exponent}, and whether all are primes
    Factors(Num, BTreeMap<Integer, Num>, bool),
    /// A whole number to be shown in a base
    Based(Integer, i32),
}

impl Value {
    /// The number to go on calculating with
    pub fn number(self) -> R<Num> {
        match self {
            Value::Num(n) | Value::Factors(n, ..) => Ok(n),
            Value::Based(n, _) => integer(n),
            Value::Bool(_) => fail("True and false aren't numbers to calculate with"),
            Value::Infinity => {
                fail("Infinity isn't a number to calculate with; it can be the end of a sum")
            }
        }
    }
}

#[derive(Default)]
pub struct Context {
    pub variables: HashMap<String, Num>,
    pub degrees: bool,
    pub notes: Vec<String>,
}

impl Context {
    fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }
}

// ---- arguments

/// A whole number that can be written out
fn written(v: &Num, what: &str) -> R<Integer> {
    if let Some(n) = v.int() {
        return Ok(n);
    }
    if !v.is_rat() && x::is_whole(v) {
        return fail(format!(
            "{what} needs a number that can be written out, and this one is too large"
        ));
    }
    fail(format!("{what} is for whole numbers"))
}

fn small(v: &Num, what: &str, limit: &str) -> R<Integer> {
    let n = written(v, what)?;
    let most = Integer::from_str_radix(&limit.replace(',', ""), 10).unwrap_or_default();
    if n.clone().abs() > most {
        return fail(format!("{what} only goes up to {limit} here"));
    }
    Ok(n)
}

// ---- the functions' table

pub enum Counts {
    /// So many
    Exactly(usize),
    /// So many, or one more
    OrMore(usize),
    /// At least one
    Any,
}

type Work = fn(&mut Context, &[Num]) -> R<Value>;

pub struct Function {
    /// The first is the one to show
    pub names: &'static [&'static str],
    counts: Counts,
    pub about: &'static str,
    pub group: &'static str,
    work: Work,
}

const POWERS: &str = "Powers and logarithms";
const ANGLES: &str = "Trigonometry";
const COMPARING: &str = "Rounding and comparing";
const NUMBERS: &str = "Whole numbers";
const BITS: &str = "Bits and bases";
const SERIES: &str = "Sums and products";

const fn f(
    names: &'static [&'static str],
    counts: Counts,
    about: &'static str,
    group: &'static str,
    work: Work,
) -> Function {
    Function { names, counts, about, group, work }
}

fn ok(n: R<Num>) -> R<Value> {
    n.map(Value::Num)
}

fn whole(n: Integer) -> R<Value> {
    ok(integer(n))
}

use Counts::{Any, Exactly, OrMore};

pub static FUNCTIONS: &[Function] = &[
    f(&["sqrt"], Exactly(1), "square root, also √x", POWERS, |_, a| ok(x::sqrt(&a[0]))),
    f(&["cbrt"], Exactly(1), "cube root, also ∛x", POWERS, |_, a| ok(x::root(&a[0], &num(3)))),
    f(&["root"], Exactly(2), "root(x, n): the n-th root", POWERS, |_, a| ok(x::root(&a[0], &a[1]))),
    f(&["exp"], Exactly(1), "e^x", POWERS, |_, a| ok(x::exp(&a[0]))),
    f(&["ln"], Exactly(1), "natural logarithm", POWERS, |_, a| ok(x::ln(&a[0]))),
    f(
        &["log"],
        OrMore(1),
        "log(x) is of base 10, log(x, b) of base b; log2(x) or log_7(x) too",
        POWERS,
        |_, a| {
            let base = a.get(1).cloned().unwrap_or_else(|| num(10));
            if base.is(1) {
                return fail("Undefined: a logarithm of base 1");
            }
            ok(x::ln(&a[0])?.div(&x::ln(&base)?))
        },
    ),
    f(&["lg"], Exactly(1), "logarithm of base 2", POWERS, |_, a| {
        ok(x::ln(&a[0])?.div(&x::ln(&num(2))?))
    }),
    f(&["sin"], Exactly(1), "", ANGLES, |c, a| ok(x::sin(&to_radians(c, &a[0])?))),
    f(&["cos"], Exactly(1), "", ANGLES, |c, a| ok(x::cos(&to_radians(c, &a[0])?))),
    f(&["tan"], Exactly(1), "", ANGLES, |c, a| ok(x::tan(&to_radians(c, &a[0])?))),
    f(&["asin", "arcsin"], Exactly(1), "", ANGLES, |c, a| ok(from_radians(c, x::asin(&a[0])?))),
    f(&["acos", "arccos"], Exactly(1), "", ANGLES, |c, a| ok(from_radians(c, x::acos(&a[0])?))),
    f(&["atan", "arctan"], Exactly(1), "", ANGLES, |c, a| ok(from_radians(c, x::atan(&a[0])?))),
    f(&["sinh"], Exactly(1), "", ANGLES, |_, a| {
        ok(x::exp(&a[0])?.sub(&x::exp(&a[0].neg())?)?.div(&num(2)))
    }),
    f(&["cosh"], Exactly(1), "", ANGLES, |_, a| {
        ok(x::exp(&a[0])?.add(&x::exp(&a[0].neg())?)?.div(&num(2)))
    }),
    f(&["tanh"], Exactly(1), "", ANGLES, |_, a| ok(tanh(&a[0]))),
    f(&["abs"], Exactly(1), "absolute value", COMPARING, |_, a| ok(abs(&a[0]))),
    f(&["sign"], Exactly(1), "-1, 0 or 1", COMPARING, |_, a| {
        Ok(Value::Num(num(x::sign(&a[0])?.into())))
    }),
    f(&["floor"], Exactly(1), "rounded down", COMPARING, |_, a| ok(x::floor(&a[0]))),
    f(&["ceil"], Exactly(1), "rounded up", COMPARING, |_, a| {
        ok(x::floor(&a[0].neg()).map(|n| n.neg()))
    }),
    f(&["trunc"], Exactly(1), "without the fraction", COMPARING, |_, a| ok(truncate(&a[0]))),
    f(&["frac"], Exactly(1), "the fraction alone", COMPARING, |_, a| {
        ok(a[0].sub(&truncate(&a[0])?))
    }),
    f(
        &["round"],
        OrMore(1),
        "round(x), or round(x, d) to d decimals; halves away from 0",
        COMPARING,
        |_, a| ok(round(&a[0], a.get(1))),
    ),
    f(&["min"], Any, "the smallest", COMPARING, |_, a| ok(extreme(a, -1))),
    f(&["max"], Any, "the largest", COMPARING, |_, a| ok(extreme(a, 1))),
    f(&["fact"], Exactly(1), "n!", NUMBERS, |_, a| ok(x::factorial(&a[0]))),
    f(
        &["C", "nCr", "binom", "choose"],
        Exactly(2),
        "C(n, k): the ways to choose k of n",
        NUMBERS,
        |_, a| ok(x::binomial(&a[0], &a[1])),
    ),
    f(&["P", "nPr"], Exactly(2), "P(n, k): the same, in order", NUMBERS, |_, a| {
        ok(x::permutations(&a[0], &a[1]))
    }),
    f(&["gcd"], Any, "greatest common divisor", NUMBERS, |_, a| {
        let mut result = Num::zero();
        for n in a {
            result = x::gcd(&result, n)?;
        }
        ok(abs(&result))
    }),
    f(&["lcm"], Any, "least common multiple", NUMBERS, |_, a| {
        let mut result = num(1);
        for n in a {
            if n.is_zero() {
                return ok(Ok(Num::zero()));
            }
            result = abs(&result.mul(n)?.div(&x::gcd(&result, n)?)?)?;
        }
        ok(Ok(result))
    }),
    f(
        &["mod"],
        Exactly(2),
        "mod(a, m), also a mod m or a % m; it has the sign of m",
        NUMBERS,
        |_, a| ok(x::modulo(&a[0], &a[1])),
    ),
    f(&["modinv"], Exactly(2), "modinv(a, m): the inverse of a modulo m", NUMBERS, |_, a| {
        inverse(&a[0], &a[1])
    }),
    f(
        &["phi"],
        Exactly(1),
        "Euler's totient: how many of 1…n have no common factor with n",
        NUMBERS,
        |_, a| {
            let n = written(&a[0], "phi")?;
            if n < 1 {
                return fail("phi is for whole numbers from 1");
            }
            let (factors, complete) = factorize(&n, MANY_TRIES);
            if !complete {
                return fail("This number is too hard to factor");
            }
            whole(factor::totient(&factors))
        },
    ),
    f(&["factor"], Exactly(1), "the prime factors", NUMBERS, |_, a| factors_of(&a[0])),
    f(&["isprime"], Exactly(1), "whether it's a prime", NUMBERS, |c, a| is_prime(c, &a[0])),
    f(&["nextprime"], Exactly(1), "the next prime", NUMBERS, |_, a| {
        next_prime(written_prime(&a[0], "nextprime")?.max(1.into()), 1)
    }),
    f(&["prevprime"], Exactly(1), "the prime before", NUMBERS, |_, a| {
        next_prime(written_prime(&a[0], "prevprime")?.max(2.into()), -1)
    }),
    f(&["fib"], Exactly(1), "Fibonacci numbers: fib(1) = fib(2) = 1", NUMBERS, |_, a| {
        ok(fibonacci(&a[0]))
    }),
    f(&["and"], Exactly(2), "also a & b", BITS, |_, a| whole(bits(&a[0])? & bits(&a[1])?)),
    f(&["or"], Exactly(2), "also a | b", BITS, |_, a| whole(bits(&a[0])? | bits(&a[1])?)),
    f(&["xor"], Exactly(2), "also a xor b", BITS, |_, a| whole(bits(&a[0])? ^ bits(&a[1])?)),
    f(&["not"], OrMore(1), "not(x) is -x-1; not(x, 8) is of an unsigned byte", BITS, |_, a| {
        let n = integer(!bits(&a[0])?)?;
        match a.get(1) {
            Some(size) => whole(unsigned(&n, size)?.0),
            None => ok(Ok(n)),
        }
    }),
    f(&["uint"], Exactly(2), "uint(x, bits): what an unsigned integer would hold", BITS, |_, a| {
        whole(unsigned(&a[0], &a[1])?.0)
    }),
    f(
        &["int"],
        Exactly(2),
        "int(x, bits): what a signed integer would hold, in two's complement",
        BITS,
        |_, a| {
            let (n, size) = unsigned(&a[0], &a[1])?;
            whole(if n.get_bit(size - 1) { n - (Integer::from(1) << size) } else { n })
        },
    ),
    f(&["popcount"], Exactly(1), "how many bits are 1", BITS, |_, a| {
        whole(written(&a[0], "popcount")?.abs().count_ones().unwrap_or(0).into())
    }),
    f(&["bitlen"], Exactly(1), "how many bits it needs", BITS, |_, a| {
        whole(written(&a[0], "bitlen")?.significant_bits().into())
    }),
    f(&["hex"], Exactly(1), "in base 16", BITS, |_, a| {
        Ok(Value::Based(written(&a[0], "hex")?, 16))
    }),
    f(&["oct"], Exactly(1), "in base 8", BITS, |_, a| Ok(Value::Based(written(&a[0], "oct")?, 8))),
    f(&["bin"], Exactly(1), "in base 2", BITS, |_, a| Ok(Value::Based(written(&a[0], "bin")?, 2))),
    f(&["base"], Exactly(2), "base(x, b): in base b, up to 36", BITS, |_, a| {
        match written(&a[1], "base")?.to_i32() {
            Some(b @ 2..=36) => Ok(Value::Based(written(&a[0], "base")?, b)),
            _ => fail("Bases go from 2 to 36 here"),
        }
    }),
    f(&["float", "double"], Exactly(1), "what a double would hold, exactly", BITS, |_, a| {
        held(&a[0], &DOUBLE)
    }),
    f(&["float32"], Exactly(1), "the same for 32 bits", BITS, |_, a| held(&a[0], &SINGLE)),
    // these two take a formula, and are worked out by series()
    f(
        &["sum"],
        Exactly(4),
        "sum(k, 1, 100, k^2); “to” can be inf in geometric ones",
        SERIES,
        |_, _| Err(Fail::Vague),
    ),
    f(&["prod"], Exactly(4), "prod(k, 1, 10, 2k)", SERIES, |_, _| Err(Fail::Vague)),
];

pub fn function(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|f| f.names.contains(&name))
}

fn constant(name: &str) -> R<Option<Value>> {
    Ok(Some(match name {
        "π" | "pi" => Value::Num(x::pi()),
        "e" => Value::Num(x::e()),
        "τ" | "tau" => Value::Num(x::pi().mul(&num(2))?),
        "φ" => Value::Num(golden()?),
        "∞" | "inf" => Value::Infinity,
        _ => return Ok(None),
    }))
}

fn golden() -> R<Num> {
    num(1).add(&x::sqrt(&num(5))?)?.div(&num(2))
}

// ---- the functions

fn to_radians(ctx: &Context, a: &Num) -> R<Num> {
    if ctx.degrees { a.mul(&x::pi())?.div(&num(180)) } else { Ok(a.clone()) }
}

fn from_radians(ctx: &Context, a: Num) -> R<Num> {
    if ctx.degrees { a.mul(&num(180))?.div(&x::pi()) } else { Ok(a) }
}

fn tanh(a: &Num) -> R<Num> {
    // not (e^a - e^-a)/(e^a + e^-a), two huge numbers for a large a
    if x::sign(a)? < 0 {
        return Ok(tanh(&a.neg())?.neg());
    }
    num(1).sub(&num(2).div(&x::exp(&a.mul(&num(2))?)?.add(&num(1))?)?)
}

fn abs(a: &Num) -> R<Num> {
    Ok(if x::sign(a)? < 0 { a.neg() } else { a.clone() })
}

fn truncate(a: &Num) -> R<Num> {
    if x::sign(a)? < 0 { Ok(x::floor(&a.neg())?.neg()) } else { x::floor(a) }
}

fn round(a: &Num, decimals: Option<&Num>) -> R<Num> {
    if x::sign(a)? < 0 {
        return Ok(round(&a.neg(), decimals)?.neg());
    }
    let scale = match decimals {
        Some(d) => x::power(&num(10), &integer(small(d, "round's decimals", "1,000")?)?)?,
        None => num(1),
    };
    x::floor(&a.mul(&scale)?.add(&x::half())?)?.div(&scale)
}

/// The largest for a side of 1, the smallest for -1
fn extreme(args: &[Num], side: i32) -> R<Num> {
    let mut best = &args[0];
    for a in &args[1..] {
        if a != best && x::compare(a, best)? == side {
            best = a;
        }
    }
    Ok(best.clone())
}

fn inverse(a: &Num, m: &Num) -> R<Value> {
    let m = written(m, "modinv")?;
    if m <= 0 {
        return fail("The modulus has to be positive");
    }
    let r = match x::residue(a, &m) {
        Err(Fail::NotWhole) => return fail("modinv is for whole numbers"),
        r => r?,
    };
    let g = Integer::from(r.gcd_ref(&m));
    if m == 1 {
        return whole(Integer::new());
    }
    match r.invert(&m) {
        Ok(n) => whole(n),
        Err(_) => fail(format!(
            "It has no inverse: both can be divided by {}",
            if g.significant_bits() < 67 { g.to_string() } else { "the same number".into() }
        )),
    }
}

fn factors_of(a: &Num) -> R<Value> {
    if a.is_zero() {
        return fail("0 has no factors");
    }
    let too_large = "Can't factor a number that isn't written out";
    if a.terms().len() != 1 || !x::is_whole(a) {
        return fail(if a.is_rat() { "factor is for whole numbers" } else { too_large });
    }
    let (mut all, mut complete) = (BTreeMap::new(), true);
    for (m, c) in a.terms() {
        let (factors, primes) = factorize(&c.numer().clone().abs(), MANY_TRIES);
        complete = primes;
        all = factors.into_iter().map(|(p, k)| (p, num(k.into()))).collect();
        for (p, e) in m {
            let x::Atom::Int(p) = p else { return fail(too_large) };
            let before = all.remove(p).unwrap_or_else(Num::zero);
            all.insert(p.clone(), before.add(e)?);
            complete = complete && factor::is_prime(p);
        }
    }
    Ok(Value::Factors(a.clone(), all, complete))
}

fn is_prime(ctx: &mut Context, a: &Num) -> R<Value> {
    let n = a.int();
    if let Some(n) = n.filter(|n| n.significant_bits() <= 12_000) {
        let prime = factor::is_prime(&n);
        if prime && n > factor::certain_limit() {
            ctx.note(
                "Prime by 40 Miller-Rabin tests, which isn't a proof, but they are wrong less \
                 than once in 10²⁴ times",
            );
        }
        return Ok(Value::Bool(prime));
    }
    if !x::is_whole(a) {
        return fail("isprime is for whole numbers");
    }
    for p in small_primes() {
        if x::residue(a, &Integer::from(*p))? == 0 {
            ctx.note(format!("It can be divided by {p}"));
            return Ok(Value::Bool(false));
        }
    }
    fail("This number is too large to test")
}

fn written_prime(a: &Num, what: &str) -> R<Integer> {
    let n = written(a, what)?;
    if n.significant_bits() > 1329 {
        return fail(format!("{what} only goes up to 400 digits here"));
    }
    Ok(n)
}

fn next_prime(mut n: Integer, step: i32) -> R<Value> {
    n += step;
    while n > 1 && !factor::is_prime(&n) {
        n += step;
    }
    if n < 2 {
        return fail("There is no prime before 2");
    }
    whole(n)
}

fn fibonacci(a: &Num) -> R<Num> {
    let n = written(a, "fib")?;
    if n < 0 {
        return fail("fib is for whole numbers from 0");
    }
    if let Some(k @ 0..=300_000) = n.to_u32() {
        return integer(Integer::from(Integer::fibonacci(k)));
    }
    // Binet's formula, exact but not written out
    let golden = golden()?;
    let other = x::power(&golden, &a.neg())?;
    let other = if n.is_odd() { other.neg() } else { other };
    x::power(&golden, a)?.sub(&other)?.div(&x::sqrt(&num(5))?)
}

fn bits(a: &Num) -> R<Integer> {
    written(a, "Bit arithmetic")
}

/// What an unsigned integer of so many bits would hold, and how many they are
fn unsigned(a: &Num, size: &Num) -> R<(Integer, u32)> {
    let size = small(size, "The number of bits", "65,536")?.to_u32().unwrap_or(0);
    if size < 1 {
        return fail("The number of bits has to be at least 1");
    }
    match x::residue(a, &(Integer::from(1) << size)) {
        Err(Fail::NotWhole) => fail("Integers hold whole numbers"),
        n => Ok((n?, size)),
    }
}

// ---- floating point

pub struct Format {
    /// Bits of the mantissa, with the one that isn't stored
    precision: u32,
    /// The exponent of the smallest number's only bit
    lowest: i32,
    /// Bits in all
    width: u32,
}

pub const DOUBLE: Format = Format { precision: 53, lowest: -1074, width: 64 };
const SINGLE: Format = Format { precision: 24, lowest: -149, width: 32 };

/// A number that a float can hold, and the float's bits
pub type Held = (Rational, u64);

/// The nearest float, ties to even. None if it overflows
fn nearest_to(r: &Rational, format: &Format) -> Option<Held> {
    if *r == 0 {
        return Some((Rational::new(), 0));
    }
    let size = r.clone().abs();
    let mut e = size.numer().significant_bits() as i32 - size.denom().significant_bits() as i32;
    if Rational::from(1) << e > size {
        e -= 1;
    }
    let mut unit = (e - format.precision as i32 + 1).max(format.lowest);
    let mut m = iv::round_even(size >> unit);
    let full = Integer::from(1) << (format.precision - 1);
    if m == Integer::from(&full * 2) {
        m = full.clone();
        unit += 1;
    }
    // the largest exponent has all bits set but the last
    let exponent_bits = format.width - format.precision;
    let biased = if m < full { 0 } else { (unit - format.lowest + 1) as u64 };
    if biased >= (1 << exponent_bits) - 1 {
        return None;
    }
    let stored = Integer::from(&m % &full).to_u64()?;
    let negative = *r < 0;
    let raw = u64::from(negative) << (format.width - 1) | biased << (format.precision - 1) | stored;
    let value = Rational::from(m) << unit;
    Some((if negative { -value } else { value }, raw))
}

pub fn nearest_float(v: &Num, format: &Format) -> R<Option<Held>> {
    if let Some(r) = v.rat() {
        return Ok(nearest_to(&r, format));
    }
    let mut prec = 60;
    while prec <= 2000 {
        let a = match x::interval(v, prec) {
            Err(Fail::Huge) => return Ok(None),
            Err(Fail::Vague) => {
                prec *= 2;
                continue;
            }
            a => a?,
        };
        let size = iv::size(&a);
        if size > 1300 {
            return Ok(None);
        }
        if size < -1300 {
            return Ok(Some((Rational::new(), 0)));
        }
        // both ends have to round to the same
        let ends = [&a.0, &a.1].map(|f| {
            // too small for any float, and too long to write out
            let exact = if iv::exponent(f) < -1300 { None } else { f.to_rational() };
            nearest_to(&exact.unwrap_or_default(), format)
        });
        if ends[0] == ends[1] {
            return Ok(ends[0].clone());
        }
        prec *= 2;
    }
    Err(Fail::Undecided)
}

fn held(a: &Num, format: &Format) -> R<Value> {
    match nearest_float(a, format)? {
        Some((r, _)) => ok(rational(r)),
        None => fail("It overflows: the result would be infinity"),
    }
}

// ---- sums and products

fn uses(node: &Node, name: &str) -> bool {
    match node {
        Node::Num(..) => false,
        Node::Name(n) => n == name,
        Node::Call(f, args) => {
            let own = matches!(f.as_str(), "sum" | "prod")
                && args.first() == Some(&Node::Name(name.into()));
            let args = if own { args.get(1..3).unwrap_or(&[]) } else { args };
            args.iter().any(|a| uses(a, name))
        }
        Node::Bin(_, a, b) => uses(a, name) || uses(b, name),
        Node::Neg(a) | Node::Post(_, a) | Node::Set(_, a) => uses(a, name),
    }
}

/// The degree of node as a polynomial in k, or None if it isn't one
fn degree(node: &Node, k: &str) -> Option<u32> {
    if !uses(node, k) {
        return Some(0);
    }
    match node {
        Node::Name(_) => Some(1),
        Node::Neg(a) => degree(a, k),
        Node::Bin(op, a, b) => {
            let (d, e) = (degree(a, k)?, degree(b, k)?);
            match (*op, &**b) {
                ("+" | "-", _) => Some(d.max(e)),
                ("*", _) => Some(d + e),
                ("/", _) if e == 0 => Some(d),
                ("^", Node::Num(_, n, zero)) if *zero == 0 && *n.denom() == 1 => {
                    let n = n.numer().to_u32()?;
                    d.checked_mul(n).filter(|d| *d <= 60)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether node is c·r^k
fn is_geometric(node: &Node, k: &str) -> bool {
    if !uses(node, k) {
        return true;
    }
    match node {
        Node::Neg(a) => is_geometric(a, k),
        Node::Bin("*" | "/", a, b) => is_geometric(a, k) && is_geometric(b, k),
        Node::Bin("^", a, b) => {
            !uses(a, k) && degree(b, k).is_some_and(|d| d <= 1) || !uses(b, k) && is_geometric(a, k)
        }
        _ => false,
    }
}

/// The name, from, to and what, where the name may also come second
pub fn series_parts(args: &[Node]) -> Option<(&str, &Node, &Node, &Node)> {
    match args {
        [Node::Name(k), start, end, body] => Some((k, start, end, body)),
        [body, Node::Name(k), start, end] => Some((k, start, end, body)),
        _ => None,
    }
}

fn series(name: &str, args: &[Node], ctx: &mut Context) -> R<Num> {
    let Some((k, start, end, body)) = series_parts(args) else {
        return fail(format!("Write it as {name}(k, from, to, what), like {name}(k, 1, 10, k^2)"));
    };
    if function(k).is_some() || constant(k)?.is_some() {
        return fail(format!("“{k}” has a meaning already: use another letter"));
    }
    let sum = name == "sum";
    let (a, b) = (eval(start, ctx)?, eval(end, ctx)?);
    let whole_bound = |v: Value| match v.number() {
        Ok(n) if x::is_whole(&n) => Ok(n),
        _ => fail("The bounds have to be whole numbers"),
    };
    let a = whole_bound(a)?;
    let b = if b == Value::Infinity { None } else { Some(whole_bound(b)?) };

    let before = ctx.variables.get(k).cloned();
    let result = add_up(sum, k, a, b, body, ctx);
    match before {
        Some(v) => ctx.variables.insert(k.into(), v),
        None => ctx.variables.remove(k),
    };
    result
}

fn add_up(sum: bool, k: &str, a: Num, b: Option<Num>, body: &Node, ctx: &mut Context) -> R<Num> {
    let mut term = |i: Num| {
        ctx.variables.insert(k.into(), i);
        eval(body, ctx)?.number()
    };
    let one = num(1);
    let Some(b) = b else {
        if !sum || !is_geometric(body, k) {
            return fail("Of the infinite sums, only geometric ones (r^k) are worked out");
        }
        let first = term(a.clone())?;
        if first.is_zero() {
            return Ok(first);
        }
        let ratio = term(a.add(&one)?)?.div(&first)?;
        if x::compare(&abs(&ratio)?, &one)? < 0 {
            return first.div(&one.sub(&ratio)?);
        }
        return fail("This sum doesn't converge");
    };
    let count = b.sub(&a)?.add(&one)?;
    if x::sign(&count)? <= 0 {
        return Ok(if sum { Num::zero() } else { one });
    }
    let n = count.int().and_then(|n| n.to_u32());
    if sum && n.is_none_or(|n| n > 50) {
        if let Some(d) = degree(body, k) {
            // Newton: the sum of f is the sum of f's differences at a, times
            // C(count, j + 1)
            let mut values = vec![];
            for i in 0..=d {
                values.push(term(a.add(&num(i.into()))?)?);
            }
            let mut total = Num::zero();
            for j in 0..=d {
                let times = x::binomial(&count, &num(i64::from(j) + 1))?;
                total = total.add(&values[0].mul(&times)?)?;
                values = values.windows(2).map(|p| p[1].sub(&p[0])).collect::<R<_>>()?;
            }
            return Ok(total);
        }
        if is_geometric(body, k) {
            let first = term(a.clone())?;
            if first.is_zero() {
                return Ok(first);
            }
            let ratio = term(a.add(&one)?)?.div(&first)?;
            if ratio == one {
                return first.mul(&count);
            }
            return first.mul(&x::power(&ratio, &count)?.sub(&one)?)?.div(&ratio.sub(&one)?);
        }
    }
    if !sum && *body == Node::Name(k.into()) && x::sign(&a)? > 0 {
        return x::factorial(&b)?.div(&x::factorial(&a.sub(&one)?)?);
    }
    let Some(n) = n.filter(|n| *n <= MAX_STEPS) else {
        return fail(if sum {
            "This has too many terms to add one by one, and no shorter way is known here"
        } else {
            "This has too many factors to multiply one by one"
        });
    };
    // in pairs, which keeps the numbers small for longer
    let mut parts = vec![];
    for i in 0..n {
        parts.push(term(a.add(&num(i.into()))?)?);
    }
    while parts.len() > 1 {
        parts = parts
            .chunks(2)
            .map(|pair| match pair {
                [p, q] if sum => p.add(q),
                [p, q] => p.mul(q),
                rest => Ok(rest[0].clone()),
            })
            .collect::<R<_>>()?;
    }
    Ok(parts.swap_remove(0))
}

// ---- the tree

fn compare(op: &str, a: Value, b: Value, ctx: &mut Context) -> R<bool> {
    let number = |v: Value| match v {
        Value::Infinity => Ok(None),
        v => v.number().map(Some),
    };
    let s = match (number(a)?, number(b)?) {
        (a, b) if a == b => 0,
        (None, _) => 1,
        (_, None) => -1,
        (Some(a), Some(b)) => match x::compare(&a, &b) {
            Err(Fail::Undecided) if matches!(op, "==" | "!=") => {
                ctx.note(format!("They are equal to {} digits. That isn't a proof", x::MAX_PREC));
                0
            }
            Err(Fail::Undecided) => {
                return fail(format!(
                    "These are equal to {} digits, so it can't be told which one is larger, if any",
                    x::MAX_PREC
                ));
            }
            s => s?,
        },
    };
    Ok(match op {
        "==" => s == 0,
        "!=" => s != 0,
        "<" => s < 0,
        ">" => s > 0,
        "<=" => s <= 0,
        _ => s >= 0,
    })
}

fn binary(op: &str, a: Num, b: Num, ctx: &mut Context) -> R<Num> {
    match op {
        "+" => a.add(&b),
        "-" => a.sub(&b),
        "*" => a.mul(&b),
        "/" => a.div(&b),
        "^" => {
            if a.is_zero() && b.is_zero() {
                ctx.note("0⁰ is taken as 1, as in combinatorics; as a limit it has no value");
            }
            x::power(&a, &b)
        }
        "//" => x::floor(&a.div(&b)?),
        "mod" => x::modulo(&a, &b),
        "<<" | ">>" => {
            if !x::is_whole(&a) || !x::is_whole(&b) {
                return fail("Shifts are for whole numbers");
            }
            if x::sign(&b)? < 0 {
                return fail("Shifts are by 0 or more");
            }
            if op == "<<" {
                a.mul(&x::power(&num(2), &b)?)
            } else {
                x::floor(&a.mul(&x::power(&num(2), &b.neg())?)?)
            }
        }
        "&" => integer(bits(&a)? & bits(&b)?),
        "|" => integer(bits(&a)? | bits(&b)?),
        _ => integer(bits(&a)? ^ bits(&b)?),
    }
}

fn call(name: &str, args: &[Node], ctx: &mut Context) -> R<Value> {
    if matches!(name, "sum" | "prod") {
        return ok(series(name, args, ctx));
    }
    let Some(f) = function(name) else { return fail(format!("“{name}” isn't known")) };
    let n = args.len();
    let (right, wanted) = match f.counts {
        Exactly(1) => (n == 1, "a number".to_string()),
        Exactly(k) => (n == k, format!("{k} numbers")),
        OrMore(k) => (n == k || n == k + 1, format!("{k} or {} numbers", k + 1)),
        Any => (n >= 1, "at least one number".to_string()),
    };
    if !right {
        return fail(format!("{name} takes {wanted}"));
    }
    let args = args.iter().map(|a| eval(a, ctx)?.number()).collect::<R<Vec<_>>>()?;
    (f.work)(ctx, &args)
}

fn eval(node: &Node, ctx: &mut Context) -> R<Value> {
    ok(match node {
        Node::Num(_, mantissa, exponent) => {
            let n = rational(mantissa.clone())?;
            if *exponent == 0 {
                Ok(n)
            } else {
                n.mul(&x::power(&num(10), &integer(exponent.clone())?)?)
            }
        }
        Node::Name(name) => {
            if let Some(value) = constant(name)? {
                return Ok(value);
            }
            match ctx.variables.get(name) {
                Some(n) => Ok(n.clone()),
                None if name == "i" => fail("Complex numbers aren't supported"),
                None => fail(format!("“{name}” isn't known. To give it a value, write {name} = …")),
            }
        }
        Node::Call(name, args) => return call(name, args, ctx),
        Node::Bin(op @ ("==" | "!=" | "<" | ">" | "<=" | ">="), a, b) => {
            let (a, b) = (eval(a, ctx)?, eval(b, ctx)?);
            return compare(op, a, b, ctx).map(Value::Bool);
        }
        Node::Bin(op, a, b) => {
            let (a, b) = (eval(a, ctx)?.number()?, eval(b, ctx)?.number()?);
            binary(op, a, b, ctx)
        }
        Node::Neg(a) => Ok(eval(a, ctx)?.number()?.neg()),
        Node::Post(sign, a) => {
            let a = eval(a, ctx)?.number()?;
            match sign {
                '!' => x::factorial(&a),
                '%' => a.div(&num(100)),
                _ if ctx.degrees => Ok(a),
                _ => a.mul(&x::pi())?.div(&num(180)),
            }
        }
        Node::Set(_, a) => return eval(a, ctx),
    })
}

pub fn evaluate(text: &str, ctx: &mut Context) -> R<(Node, Value)> {
    let node = parse(text, &|name| function(name).is_some())?;
    if let Node::Set(name, _) = &node
        && (name == "ans" || constant(name)?.is_some())
    {
        return fail(format!("“{name}” has a meaning already: use another name"));
    }
    let value = eval(&node, ctx)?;
    if matches!(node, Node::Set(..)) && matches!(value, Value::Bool(_) | Value::Infinity) {
        return fail("Only numbers can have a name");
    }
    Ok((node, value))
}

/// 10^n
pub fn ten_to(n: u32) -> Integer {
    Integer::from(10).pow(n)
}
