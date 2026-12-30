// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exact real numbers.
//!
//! A Num is a sum of terms, each a fraction times powers of atoms. An atom is
//! an integer (2 in √2, or in 2^1000000000, which isn't written out), π, e,
//! or a function's value that has no simpler form. The exponents are Nums
//! themselves, so 9^9^9^9 is a small object.
//!
//! Equal numbers mostly have the same terms, so that √8 - 2√2 is 0 and not
//! 10^-30. What the terms don't tell (the sign, the digits) comes from
//! intervals.

use crate::factor::{FEW_TRIES, factorize, totient};
use crate::fail::{Fail, R, fail};
use crate::interval::{self as iv, Interval};
use rug::ops::{NegAssign, Pow, RemRounding};
use rug::{Integer, Rational};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Integers are written out up to this size (about 79,000 digits)
pub const MAX_BITS: u32 = 1 << 18;
/// and exist in calculations up to this size
const MAX_COEF_BITS: u32 = 1 << 22;
/// The most digits tried to tell a number from another
pub const MAX_PREC: u32 = 1000;
/// How deep in each other exponents and arguments may be
const MAX_LEVELS: u32 = 400;

/// In the order in which they are shown
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Atom {
    E,
    Pi,
    Asin(Num),
    Atan(Num),
    Cos(Num),
    /// n!, too large to be written out
    Fact(Num),
    /// The logarithm of an atom above 1
    #[allow(clippy::enum_variant_names)]
    LnAtom(Rc<Atom>),
    Ln(Num),
    Sin(Num),
    /// A positive sum, in powers that can't be multiplied out
    Sum(Num),
    /// Above 1
    Int(Integer),
}

/// Atoms and their exponents, sorted
pub type Mono = Vec<(Atom, Num)>;
pub type Terms = BTreeMap<Mono, Rational>;

#[derive(Debug)]
struct Inner {
    hash: u64,
    terms: Terms,
}

#[derive(Clone, Debug)]
pub struct Num(Rc<Inner>);

impl PartialEq for Num {
    fn eq(&self, other: &Num) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
            || self.0.hash == other.0.hash && self.0.terms == other.0.terms
    }
}

impl Eq for Num {}

impl PartialOrd for Num {
    fn partial_cmp(&self, other: &Num) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Num {
    fn cmp(&self, other: &Num) -> std::cmp::Ordering {
        if self == other { std::cmp::Ordering::Equal } else { self.0.terms.cmp(&other.0.terms) }
    }
}

impl Hash for Num {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.0.hash);
    }
}

/// Remembers the results of a function that only depends on its arguments
macro_rules! remember {
    ($key:expr, $K:ty => $V:ty, $work:expr) => {{
        thread_local!(static KNOWN: RefCell<HashMap<$K, $V>> = RefCell::default());
        let key: $K = $key;
        if let Some(known) = KNOWN.with_borrow(|k| k.get(&key).cloned()) {
            return Ok(known);
        }
        let result: R<$V> = $work;
        if let Ok(value) = &result {
            KNOWN.with_borrow_mut(|k| {
                if k.len() > 4000 {
                    k.clear();
                }
                k.insert(key, value.clone());
            });
        }
        result
    }};
}

impl Num {
    pub fn from_terms(terms: Terms) -> Num {
        let mut hasher = DefaultHasher::new();
        terms.hash(&mut hasher);
        Num(Rc::new(Inner { hash: hasher.finish(), terms }))
    }

    pub fn terms(&self) -> &Terms {
        &self.0.terms
    }

    pub fn zero() -> Num {
        Num::from_terms(Terms::new())
    }

    pub fn is_zero(&self) -> bool {
        self.0.terms.is_empty()
    }

    fn single(m: Mono, c: Rational) -> Num {
        Num::from_terms(Terms::from([(m, c)]))
    }

    /// Its only term
    fn term(&self) -> Option<(&Mono, &Rational)> {
        if self.terms().len() == 1 { self.terms().iter().next() } else { None }
    }

    /// The number as a fraction, if it is one
    pub fn rat(&self) -> Option<Rational> {
        if self.is_zero() {
            return Some(Rational::new());
        }
        self.term().filter(|(m, _)| m.is_empty()).map(|(_, c)| c.clone())
    }

    pub fn is_rat(&self) -> bool {
        self.is_zero() || self.term().is_some_and(|(m, _)| m.is_empty())
    }

    /// The number as an integer, if it is one that is written out
    pub fn int(&self) -> Option<Integer> {
        if self.is_zero() {
            return Some(Integer::new());
        }
        self.term().filter(|(m, c)| m.is_empty() && *c.denom() == 1).map(|(_, c)| c.numer().clone())
    }

    fn small_int(&self) -> Option<i32> {
        self.int().and_then(|n| n.to_i32())
    }

    pub fn is(&self, n: i32) -> bool {
        self.int().is_some_and(|i| i == n)
    }

    pub fn neg(&self) -> Num {
        Num::from_terms(self.terms().iter().map(|(m, c)| (m.clone(), Rational::from(-c))).collect())
    }

    pub fn add(&self, other: &Num) -> R<Num> {
        let mut terms = self.terms().clone();
        for (m, c) in other.terms() {
            add_term(&mut terms, m, c);
        }
        simplify_sum(terms)
    }

    pub fn sub(&self, other: &Num) -> R<Num> {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Num) -> R<Num> {
        if self.is_zero() || other.is_zero() {
            return Ok(Num::zero());
        }
        if let (Some(a), Some(b)) = (self.rat(), other.rat()) {
            return rational(a * b);
        }
        if self.terms().len() * other.terms().len() > 4000 {
            return fail("The exact form of this has too many terms");
        }
        let mut total = Num::zero();
        for (m1, c1) in self.terms() {
            for (m2, c2) in other.terms() {
                total = total.add(&make_term(Rational::from(c1 * c2), join(m1, m2))?)?;
            }
        }
        Ok(total)
    }

    pub fn div(&self, other: &Num) -> R<Num> {
        if other.terms().len() > 1
            && let Some(q) = proportion(self, other)?
        {
            return Ok(q);
        }
        self.mul(&reciprocal(other)?)
    }
}

fn add_term(terms: &mut Terms, m: &Mono, c: &Rational) {
    let sum = match terms.get(m) {
        Some(before) => Rational::from(before + c),
        None => c.clone(),
    };
    if sum == 0 {
        terms.remove(m);
    } else {
        terms.insert(m.clone(), sum);
    }
}

fn join(a: &Mono, b: &Mono) -> Mono {
    a.iter().chain(b).cloned().collect()
}

/// Of a small number
pub fn num(n: i64) -> Num {
    small(Rational::from(n))
}

pub fn half() -> Num {
    small(Rational::from((1, 2)))
}

/// Of a number that is known not to be too large
fn small(r: Rational) -> Num {
    if r == 0 { Num::zero() } else { Num::single(Mono::new(), r) }
}

pub fn rational(r: Rational) -> R<Num> {
    if rational_bits(&r) > MAX_COEF_BITS { make_term(r, vec![]) } else { Ok(small(r)) }
}

pub fn integer(n: Integer) -> R<Num> {
    rational(Rational::from(n))
}

fn rational_bits(r: &Rational) -> u32 {
    r.numer().significant_bits().max(r.denom().significant_bits())
}

pub fn atom(a: Atom) -> Num {
    atom_to(a, num(1))
}

fn atom_to(a: Atom, exponent: Num) -> Num {
    Num::single(vec![(a, exponent)], Rational::from(1))
}

pub fn pi() -> Num {
    atom(Atom::Pi)
}

pub fn e() -> Num {
    atom(Atom::E)
}

/// The part of an exponent that is a plain number
fn plain_part(e: &Num) -> Rational {
    e.terms().get(&Mono::new()).cloned().unwrap_or_default()
}

fn floor_rational(r: &Rational) -> Integer {
    Integer::from(r.floor_ref())
}

fn negated(m: &Mono) -> Mono {
    m.iter().map(|(a, e)| (a.clone(), e.neg())).collect()
}

type Powers = BTreeMap<Atom, Num>;

fn add_power(powers: &mut Powers, a: Atom, e: &Num) -> R<()> {
    let sum = match powers.get(&a) {
        Some(before) => before.add(e)?,
        None => e.clone(),
    };
    powers.insert(a, sum);
    Ok(())
}

/// The Num of c times the factors
fn make_term(mut c: Rational, factors: Mono) -> R<Num> {
    if c == 0 {
        return Ok(Num::zero());
    }
    let mut powers = Powers::new();
    for (a, e) in factors {
        add_power(&mut powers, a, &e)?;
    }
    fold_factorials(&mut powers)?;
    let mut expand = vec![];
    for a in powers.keys().cloned().collect::<Vec<_>>() {
        let e = powers[&a].clone();
        if e.is_zero() {
            powers.remove(&a);
            continue;
        }
        match &a {
            Atom::Int(n) => integer_power(&mut powers, n, e, &mut c)?,
            Atom::Sum(x) => {
                if let Some(k @ 1..=8) = e.small_int() {
                    expand.push(power_int(x, k as u32)?);
                    powers.remove(&a);
                }
            }
            _ => (),
        }
    }
    // what is too large to go on calculating with becomes an atom
    if c.numer().significant_bits() > MAX_COEF_BITS {
        let n = c.numer().clone().abs();
        c /= &n;
        add_power(&mut powers, Atom::Int(n), &num(1))?;
    }
    if c.denom().significant_bits() > MAX_COEF_BITS {
        let n = c.denom().clone();
        c *= &n;
        add_power(&mut powers, Atom::Int(n), &num(-1))?;
    }
    powers.retain(|_, e| !e.is_zero());
    let mut result = Num::single(powers.into_iter().collect(), c);
    for x in expand {
        result = result.mul(&x)?;
    }
    Ok(result)
}

/// Moves n^e's whole part to the fraction c, if it can be written out
fn integer_power(powers: &mut Powers, n: &Integer, e: Num, c: &mut Rational) -> R<()> {
    let whole = floor_rational(&plain_part(&e));
    if whole == 0 {
        return Ok(());
    }
    let e = match whole.to_i32() {
        Some(k)
            if u64::from(k.unsigned_abs()) * u64::from(n.significant_bits())
                <= u64::from(MAX_BITS) =>
        {
            *c *= Rational::from(n).pow(k);
            e.sub(&num(k.into()))?
        }
        _ => {
            // all of n's powers go there, so that it's always the same term
            let (mut top, mut bottom) = std::mem::take(c).into_numer_denom();
            let up = top.remove_factor_mut(n);
            let down = bottom.remove_factor_mut(n);
            *c = Rational::from((top, bottom));
            e.add(&num(i64::from(up) - i64::from(down)))?
        }
    };
    if e.is_zero() {
        powers.remove(&Atom::Int(n.clone()));
    } else {
        powers.insert(Atom::Int(n.clone()), e);
    }
    Ok(())
}

/// n!/m! is a short product when n and m are close
fn fold_factorials(powers: &mut Powers) -> R<()> {
    let facts: Vec<(Atom, Integer)> = powers
        .keys()
        .filter_map(|a| match a {
            Atom::Fact(n) => Some((a.clone(), n.int()?)),
            _ => None,
        })
        .collect();
    for (a, n) in &facts {
        for (b, m) in &facts {
            let (Some(i), Some(j)) = (powers.get(a), powers.get(b)) else { continue };
            let (Some(i), Some(j)) = (i.int(), j.int()) else { continue };
            let gap = Integer::from(n - m);
            let short = gap > 0
                && gap <= 2000
                && Integer::from(&gap * n.significant_bits()) <= MAX_COEF_BITS;
            if (i < 0) != (j < 0) && short {
                // a^i b^j = (a/b)^i b^(i+j)
                let mut ratio = Integer::from(1);
                for k in 1..=gap.to_u32().unwrap_or(0) {
                    ratio *= Integer::from(m + k);
                }
                powers.remove(a);
                powers.insert(b.clone(), integer(Integer::from(&i + &j))?);
                add_power(powers, Atom::Int(ratio), &integer(i)?)?;
            }
        }
    }
    Ok(())
}

fn is_huge_term(m: &Mono) -> bool {
    m.iter().any(|(a, e)| {
        matches!(a, Atom::Int(_)) && {
            let c = plain_part(e);
            !(-1..=1).contains(&c)
        }
    })
}

fn is_negative_int(e: &Num) -> bool {
    e.int().is_some_and(|n| n < 0)
}

fn simplify_sum(mut terms: Terms) -> R<Num> {
    if terms.len() < 2 {
        return Ok(Num::from_terms(terms));
    }
    // 2^(N+1) - 2^N is 2^N
    let huge: Vec<Mono> = terms.keys().filter(|m| is_huge_term(m)).take(40).cloned().collect();
    for (i, m1) in huge.iter().enumerate() {
        for m2 in &huge[i + 1..] {
            let c = Rational::from(&terms[m1] / &terms[m2]);
            if let Some(r) = make_term(c, join(m1, &negated(m2)))?.rat() {
                terms.remove(m1);
                let c = terms.remove(m2).unwrap_or_default() * (r + 1u32);
                return Num::from_terms(terms).add(&make_term(c, m2.clone())?);
            }
        }
    }
    // (a·x + b·x)/(a + b) is x
    let mut sums: Vec<&Atom> = terms
        .keys()
        .flatten()
        .filter(|(a, e)| matches!(a, Atom::Sum(_)) && is_negative_int(e))
        .map(|(a, _)| a)
        .collect();
    sums.sort();
    sums.dedup();
    for a in sums {
        let Atom::Sum(divisor) = a else { continue };
        let mut groups: BTreeMap<Num, (Terms, Vec<Mono>)> = BTreeMap::new();
        for (m, c) in &terms {
            let Some((_, e)) = m.iter().find(|(b, e)| b == a && is_negative_int(e)) else {
                continue;
            };
            let rest = m.iter().filter(|(b, _)| b != a).cloned().collect();
            let group = groups.entry(e.clone()).or_default();
            group.0.insert(rest, c.clone());
            group.1.push(m.clone());
        }
        for (e, (group, gone)) in groups {
            if let Some(mut q) = proportion(&Num::from_terms(group), divisor)? {
                if !e.is(-1) {
                    q = q.mul(&atom_to(a.clone(), e.add(&num(1))?))?;
                }
                let rest = terms
                    .iter()
                    .filter(|(m, _)| !gone.contains(m))
                    .map(|(m, c)| (m.clone(), c.clone()))
                    .collect();
                return Num::from_terms(rest).add(&q);
            }
        }
    }
    Ok(Num::from_terms(terms))
}

/// The same term for all multiples of a number. Of numbers other than 0
fn first(x: &Num) -> (&Mono, &Rational) {
    let mut terms = x.terms().iter();
    let start = terms.next().expect("a number other than 0");
    if start.0.is_empty() { terms.next().unwrap_or(start) } else { start }
}

/// One answer for x and the other for -x, also when their signs aren't known
fn is_negative(x: &Num) -> bool {
    match sign(x) {
        Ok(s) => s < 0,
        Err(_) => *first(x).1 < 0,
    }
}

/// The number that leaves whole numbers without a common factor when all are
/// divided by it
pub fn common_part<'a>(all: impl Iterator<Item = &'a Rational>) -> Rational {
    let (mut top, mut bottom) = (Integer::new(), Integer::from(1));
    for r in all {
        top.gcd_mut(r.numer());
        bottom.lcm_mut(r.denom());
    }
    Rational::from((top, bottom))
}

fn reciprocal_term(m: &Mono, c: &Rational) -> R<Num> {
    make_term(Rational::from(c.recip_ref()), negated(m))
}

/// q if x is q·y, with q a single term
fn proportion(x: &Num, y: &Num) -> R<Option<Num>> {
    if x.terms().len() != y.terms().len() || x.terms().len() > 60 {
        return Ok(None);
    }
    let (m, c) = first(y);
    let lead = reciprocal_term(m, c)?;
    for (m, c) in x.terms() {
        let q = Num::single(m.clone(), c.clone()).mul(&lead)?;
        if q.terms().len() == 1 && plain_product(&q, y)? == *x.terms() {
            return Ok(Some(q));
        }
    }
    Ok(None)
}

fn plain_product(q: &Num, y: &Num) -> R<Terms> {
    let mut total = Terms::new();
    if let Some((qm, qc)) = q.term() {
        for (m, c) in y.terms() {
            for (m, c) in make_term(Rational::from(qc * c), join(qm, m))?.terms() {
                add_term(&mut total, m, c);
            }
        }
    }
    Ok(total)
}

// ---- the number line: signs, sizes and digits

/// The part (n!/(n-k)!)^e of a term, of a huge n and a k far below it. The
/// logarithms of its factorials are too close to tell them apart
struct Falling {
    n: Num,
    k: Integer,
    e: Num,
}

/// Takes such parts out of a term
fn take_falling(m: &Mono) -> R<(Vec<Falling>, Cow<'_, Mono>)> {
    let mut found = vec![];
    let mut rest = Cow::Borrowed(m);
    let factorials: Vec<(&Num, &Num)> = m
        .iter()
        .filter_map(|(a, e)| if let Atom::Fact(n) = a { Some((n, e)) } else { None })
        .collect();
    if factorials.len() < 2 {
        return Ok((found, rest));
    }
    for (n, e) in &factorials {
        for (lower, other) in &factorials {
            let Some(k) = n.sub(lower)?.int().filter(|k| *k > 0) else { continue };
            if **e != other.neg() || !rest.iter().any(|(a, _)| *a == Atom::Fact((*n).clone())) {
                continue;
            }
            // n is past what the most digits can tell from n-1
            let size = ln_interval(n, 30)?;
            if size.0 < 3 * MAX_PREC || size.0 < k.significant_bits() + 100 {
                continue;
            }
            rest.to_mut().retain(|(a, _)| !matches!(a, Atom::Fact(x) if x == *n || x == *lower));
            found.push(Falling { n: (*n).clone(), k, e: (*e).clone() });
        }
    }
    Ok((found, rest))
}

/// Its logarithm: n!/(n-k)! is a product of k numbers up to n
fn ln_falling(part: &Falling, prec: u32) -> R<Interval> {
    let least = part.n.sub(&integer(Integer::from(&part.k - 1))?)?;
    let one = (ln_interval(&least, prec)?.0, ln_interval(&part.n, prec)?.1);
    let all = iv::mul(&one, &iv::from_integer(&part.k, prec), prec)?;
    iv::mul(&all, &interval(&part.e, prec)?, prec)
}

/// The interval of one term. Fails as Huge if it is too large
fn term_interval(m: &Mono, c: &Rational, prec: u32) -> R<Interval> {
    let mut result = iv::from_rational(c, prec);
    let mut logs: Option<Interval> = None;
    let (falling, rest) = take_falling(m)?;
    for part in &falling {
        let part = ln_falling(part, prec)?;
        logs = Some(match logs {
            Some(logs) => iv::add(&logs, &part, prec)?,
            None => part,
        });
    }
    for (a, e) in rest.iter() {
        if let Some(n @ -8..=8) = e.small_int()
            && !matches!(a, Atom::Int(_))
        {
            match atom_interval(a, prec).and_then(|x| iv::int_power(&x, n, prec)) {
                Ok(x) => {
                    result = iv::mul(&result, &x, prec)?;
                    continue;
                }
                Err(Fail::Huge) => (),
                Err(other) => return Err(other),
            }
        }
        let part = match interval(e, prec).and_then(|x| iv::mul(&x, &ln_atom(a, prec)?, prec)) {
            Ok(part) => part,
            Err(Fail::Huge) => {
                let size = ln_size(&Num::single(m.clone(), Rational::from(1)))?;
                if sign(&size)? > 0 {
                    return Err(Fail::Huge);
                }
                let (zero, tiny) = (rug::Float::new(32), iv::tiny());
                return Ok(if *c > 0 { (zero, tiny) } else { (-tiny, zero) });
            }
            Err(other) => return Err(other),
        };
        logs = Some(match logs {
            Some(logs) => iv::add(&logs, &part, prec)?,
            None => part,
        });
    }
    if let Some(logs) = logs {
        result = iv::mul(&result, &iv::exp(&logs, prec)?, prec)?;
    }
    Ok(result)
}

/// How many calculations of intervals are inside each other
struct Level;

thread_local!(static LEVEL: Cell<u32> = const { Cell::new(0) });

impl Level {
    fn enter() -> R<Level> {
        LEVEL.set(LEVEL.get() + 1);
        let level = Level;
        if LEVEL.get() > MAX_LEVELS {
            fail("This has too many levels to work out")
        } else {
            Ok(level)
        }
    }
}

impl Drop for Level {
    fn drop(&mut self) {
        LEVEL.set(LEVEL.get() - 1);
    }
}

pub fn interval(x: &Num, prec: u32) -> R<Interval> {
    let _level = Level::enter()?;
    remember!((x.clone(), prec), (Num, u32) => Interval, {
        let mut total: Option<Interval> = None;
        for (m, c) in x.terms() {
            let t = term_interval(m, c, prec)?;
            total = Some(match total {
                Some(total) => iv::add(&total, &t, prec)?,
                None => t,
            });
        }
        Ok(total.unwrap_or_else(|| iv::point(0)))
    })
}

fn atom_interval(a: &Atom, prec: u32) -> R<Interval> {
    remember!((a.clone(), prec), (Atom, u32) => Interval, {
        Ok(match a {
            Atom::Int(n) => iv::from_integer(n, prec),
            Atom::Pi => iv::pi(prec),
            Atom::E => iv::exp(&iv::point(1), prec)?,
            Atom::Sum(x) => interval(x, prec)?,
            Atom::Ln(x) => ln_interval(x, prec)?,
            Atom::LnAtom(a) => ln_atom(a, prec)?,
            Atom::Fact(_) => iv::exp(&ln_atom(a, prec)?, prec)?,
            Atom::Atan(x) => match interval(x, prec) {
                Err(Fail::Huge) => iv::atan_of_huge(sign(x)?, prec),
                inner => iv::atan(&inner?, prec),
            },
            Atom::Sin(x) | Atom::Cos(x) | Atom::Asin(x) => match interval(x, prec) {
                Err(Fail::Huge) => iv::unit_range(),
                inner => {
                    let inner = inner?;
                    match a {
                        Atom::Sin(_) => iv::sin(&inner, prec),
                        Atom::Cos(_) => iv::cos(&inner, prec),
                        _ => iv::asin(&inner, prec),
                    }
                }
            },
        })
    })
}

fn ln_atom(a: &Atom, prec: u32) -> R<Interval> {
    remember!((a.clone(), prec), (Atom, u32) => Interval, {
        match a {
            Atom::E => Ok(iv::point(1)),
            Atom::Fact(n) => iv::ln_factorial(&interval(n, prec)?, prec),
            Atom::Sum(x) => ln_interval(x, prec),
            _ => match atom_interval(a, prec) {
                Err(Fail::Huge) => ln_interval(&ln_size(&atom(a.clone()))?, prec),
                x => iv::ln(&x?, prec),
            },
        }
    })
}

/// The interval of ln(x), also for an x that is itself too large
pub fn ln_interval(x: &Num, prec: u32) -> R<Interval> {
    match interval(x, prec).and_then(|x| iv::ln(&x, prec)) {
        Err(Fail::Huge | Fail::Vague) => (),
        done => return done,
    }
    let (m, c) = biggest(x)?;
    let mut result = iv::ln(&iv::from_rational(&c.clone().abs(), prec), prec)?;
    for (a, e) in &m {
        let part = iv::mul(&interval(e, prec)?, &ln_atom(a, prec)?, prec)?;
        result = iv::add(&result, &part, prec)?;
    }
    if x.terms().len() > 1 {
        let rest = interval(&ratio_to(x, &m, &c)?, prec)?;
        result = iv::add(&result, &iv::ln(&rest, prec)?, prec)?;
    }
    Ok(result)
}

/// x divided by its term c·m
fn ratio_to(x: &Num, m: &Mono, c: &Rational) -> R<Num> {
    let lead = reciprocal_term(m, c)?;
    let mut total = Num::zero();
    for (m, c) in x.terms() {
        total = total.add(&Num::single(m.clone(), c.clone()).mul(&lead)?)?;
    }
    Ok(total)
}

/// ln|x| of a single term x. Only to compare sizes and to show a few digits:
/// for factorials it leaves out what can't matter
pub fn ln_size(x: &Num) -> R<Num> {
    let Some((m, c)) = x.term() else { return Err(Fail::Vague) };
    let mut total = ln_rational(&c.clone().abs())?;
    let (falling, rest) = take_falling(m)?;
    for Falling { n, k, e } in falling {
        total = total.add(&e.mul(&integer(k)?)?.mul(&ln(&n)?)?)?;
    }
    for (a, e) in rest.iter() {
        let part = match a {
            Atom::Fact(n) => e.mul(&ln_factorial_size(n)?)?,
            // a logarithm that is itself too large for an interval
            Atom::LnAtom(b) if is_too_large(a) => match &**b {
                Atom::Fact(n) => e.mul(&ln(&ln_factorial_size(n)?)?)?,
                _ => e.mul(&ln_of_atom(a))?,
            },
            Atom::Ln(x) if is_too_large(a) => {
                let (m, c) = biggest(x)?;
                e.mul(&ln(&ln_size(&Num::single(m, c))?)?)?
            }
            _ if atom_sign(a)? < 0 => e.mul(&ln(&atom(a.clone()).neg())?)?,
            _ => e.mul(&ln_of_atom(a))?,
        };
        total = total.add(&part)?;
    }
    Ok(total)
}

/// About ln(n!), for a large n
fn ln_factorial_size(n: &Num) -> R<Num> {
    n.mul(&ln(n)?.sub(&num(1))?)
}

fn is_too_large(a: &Atom) -> bool {
    matches!(atom_interval(a, 30), Err(Fail::Huge))
}

/// The term of x with the largest size
pub fn biggest(x: &Num) -> R<(Mono, Rational)> {
    let mut best: Option<(&Mono, &Rational, Num)> = None;
    for (m, c) in x.terms() {
        let size = ln_size(&Num::single(m.clone(), c.clone()))?;
        let larger = match &best {
            Some((.., most)) => compare(&size, most)? > 0,
            None => true,
        };
        if larger {
            best = Some((m, c, size));
        }
    }
    let (m, c, _) = best.ok_or(Fail::Vague)?;
    Ok((m.clone(), c.clone()))
}

fn sides(a: &Interval) -> i32 {
    i32::from(a.0 > 0) - i32::from(a.1 < 0)
}

fn sign_of(c: &Rational) -> i32 {
    if *c < 0 { -1 } else { 1 }
}

/// 1, 0 or -1
pub fn sign(x: &Num) -> R<i32> {
    if x.is_zero() {
        return Ok(0);
    }
    if let Some((m, c)) = x.term() {
        let mut s = sign_of(c);
        for (a, e) in m {
            if e.int().is_none_or(|n| n.is_odd()) {
                s *= atom_sign(a)?;
            }
        }
        return Ok(s);
    }
    remember!(x.clone(), Num => i32, sign_of_sum(x))
}

fn sign_of_sum(x: &Num) -> R<i32> {
    let mut huge = false;
    for prec in [30, 120, 480, MAX_PREC + 30] {
        match interval(x, prec) {
            Ok(a) if sides(&a) != 0 => return Ok(sides(&a)),
            Ok(a) if iv::is_tiny(&a) => huge = true,
            Ok(_) | Err(Fail::Vague) => (),
            Err(Fail::Huge) => huge = true,
            Err(other) => return Err(other),
        }
        if huge {
            break;
        }
    }
    if huge {
        let (m, c) = biggest(x)?;
        let rest = ratio_to(x, &m, &c)?;
        for prec in [30, 300, MAX_PREC] {
            match interval(&rest, prec) {
                Ok(a) if sides(&a) != 0 => return Ok(sides(&a) * sign_of(&c)),
                Ok(_) | Err(Fail::Vague) => (),
                Err(other) => return Err(other),
            }
        }
    }
    Err(Fail::Undecided)
}

pub fn atom_sign(a: &Atom) -> R<i32> {
    match a {
        Atom::Int(_) | Atom::Pi | Atom::E | Atom::Sum(_) | Atom::Fact(_) | Atom::LnAtom(_) => {
            return Ok(1);
        }
        Atom::Asin(x) | Atom::Atan(x) => return sign(x),
        Atom::Ln(x) => return sign(&x.sub(&num(1))?),
        Atom::Sin(_) | Atom::Cos(_) => (),
    }
    for prec in [30, 120, 480, MAX_PREC + 30] {
        let x = match atom_interval(a, prec) {
            Err(Fail::Vague) => continue,
            x => x?,
        };
        if sides(&x) != 0 {
            return Ok(sides(&x));
        }
        if prec > MAX_PREC && x.0 == -1 && x.1 == 1 {
            return fail(format!(
                "Working out the {} of a number this large needs too many digits of π",
                if matches!(a, Atom::Sin(_)) { "sine" } else { "cosine" }
            ));
        }
    }
    Err(Fail::Undecided)
}

pub fn compare(x: &Num, y: &Num) -> R<i32> {
    sign(&x.sub(y)?)
}

// ---- operations

fn power_int(x: &Num, mut n: u32) -> R<Num> {
    let (mut result, mut x) = (num(1), x.clone());
    while n > 0 {
        if n & 1 == 1 {
            result = result.mul(&x)?;
        }
        n >>= 1;
        if n > 0 {
            x = x.mul(&x)?;
        }
    }
    Ok(result)
}

/// Whether it's a sum of square roots
fn is_surd(x: &Num) -> bool {
    let half = half();
    x.terms().keys().flatten().all(|(a, e)| matches!(a, Atom::Int(_)) && *e == half)
}

pub fn reciprocal(x: &Num) -> R<Num> {
    if x.is_zero() {
        return fail("Undefined: division by zero");
    }
    if let Some((m, c)) = x.term() {
        if !m.is_empty() && sign(x)? == 0 {
            return fail("Undefined: division by zero");
        }
        return reciprocal_term(m, c);
    }
    if is_surd(x) && x.terms().len() <= 8 {
        // 1/(a + b√p) = (a - b√p)/(a² - b²p)
        let p = x.terms().keys().flatten().map(|(a, _)| a).max().cloned();
        let conjugate = Num::from_terms(
            x.terms()
                .iter()
                .map(|(m, c)| {
                    let has = m.iter().any(|(a, _)| Some(a) == p.as_ref());
                    (m.clone(), if has { Rational::from(-c) } else { c.clone() })
                })
                .collect(),
        );
        return conjugate.mul(&reciprocal(&x.mul(&conjugate)?)?);
    }
    let s = match sign(x) {
        Err(Fail::Undecided) => {
            return fail("Division by something that can't be told from zero");
        }
        s => s?,
    };
    let mut scale = if x.terms().keys().any(is_huge_term) {
        Rational::from(1)
    } else {
        common_part(x.terms().values())
    };
    if s < 0 {
        scale.neg_assign();
    }
    let scale = small(scale.recip());
    scale.mul(&atom_to(Atom::Sum(x.mul(&scale)?), num(-1)))
}

pub fn power(x: &Num, y: &Num) -> R<Num> {
    let n = y.int();
    if y.is_zero() {
        return Ok(num(1));
    }
    if y.is(1) {
        return Ok(x.clone());
    }
    if x.is_zero() {
        if sign(y)? < 0 {
            return fail("Undefined: division by zero");
        }
        return Ok(Num::zero());
    }
    if x.is(1) {
        return Ok(x.clone());
    }
    if let Some((m, c)) = x.term() {
        if n.is_some() {
            return single_power(m, c, y);
        }
        let s = sign(x)?;
        if s < 0 {
            return negative_power(x, y);
        }
        if x.is_rat() && has_sum(y) {
            // 10^(ln 5/ln 10) = e^(ln 5)
            let z = y.mul(&ln(x)?)?;
            if !has_sum(&z) {
                return exp(&z);
            }
        }
        return if all_positive(m)? {
            single_power(m, c, y)
        } else {
            atom_power(&Atom::Sum(x.clone()), y)
        };
    }
    if let Some(n) = &n {
        let size = x.terms().values().map(rational_bits).max().unwrap_or(0) + 4;
        let fits =
            is_surd(x) && Integer::from(n.abs_ref()) * size * x.terms().len() as u32 <= MAX_BITS;
        let k = n.to_i32().unwrap_or(0);
        if k > 0 && (k <= 8 || fits) {
            return power_int(x, k as u32);
        }
        if *n < 0 {
            let x = reciprocal(x)?;
            return if fits { power_int(&x, k.unsigned_abs()) } else { power(&x, &y.neg()) };
        }
    }
    if sign(x)? < 0 {
        return match n {
            Some(n) => {
                let result = power(&x.neg(), y)?;
                Ok(if n.is_odd() { result.neg() } else { result })
            }
            None => negative_power(x, y),
        };
    }
    atom_power(&Atom::Sum(x.clone()), y)
}

fn all_positive(m: &Mono) -> R<bool> {
    for (a, _) in m {
        if atom_sign(a)? <= 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn has_sum(x: &Num) -> bool {
    x.terms().keys().flatten().any(|(a, _)| matches!(a, Atom::Sum(_)))
}

/// Whether a whole number is odd, or None if it isn't whole or not known
fn is_odd(y: &Num) -> Option<bool> {
    residue(y, &Integer::from(2)).ok().map(|r| r == 1)
}

fn negative_power(x: &Num, y: &Num) -> R<Num> {
    if let Some(odd) = is_odd(y) {
        let result = power(&x.neg(), y)?;
        return Ok(if odd { result.neg() } else { result });
    }
    if let Some(r) = y.rat()
        && r.denom().is_odd()
    {
        return fail(format!(
            "A negative number to the power of a fraction isn't real here. For the real root, \
             use root(x, {})",
            r.denom()
        ));
    }
    fail("Not a real number: it's an even root or a non-whole power of a negative number")
}

/// (c·m)^y, of positive atoms or for a whole y
fn single_power(m: &Mono, c: &Rational, y: &Num) -> R<Num> {
    let mut result = num(1);
    if *c < 0 && is_odd(y) == Some(true) {
        result = num(-1);
    }
    let c = c.clone().abs();
    match y.small_int() {
        Some(n)
            if u64::from(n.unsigned_abs()) * u64::from(rational_bits(&c))
                <= u64::from(MAX_BITS) =>
        {
            result = result.mul(&rational(c.pow(n))?)?;
        }
        _ => {
            for (part, s) in [(c.numer(), 1), (c.denom(), -1)] {
                if *part == 1 {
                    continue;
                }
                for (p, k) in factorize(part, FEW_TRIES).0 {
                    let e = y.mul(&num(i64::from(k) * s))?;
                    result = result.mul(&atom_power(&Atom::Int(p), &e)?)?;
                }
            }
        }
    }
    for (a, e) in m {
        result = result.mul(&atom_power(a, &e.mul(y)?)?)?;
    }
    Ok(result)
}

/// a^y, where parts of y may be logarithms that cancel out
fn atom_power(a: &Atom, y: &Num) -> R<Num> {
    let one = Rational::from(1);
    if y.is_rat() || !matches!(a, Atom::E | Atom::Int(_)) {
        return make_term(one, vec![(a.clone(), y.clone())]);
    }
    let (mut rest, mut result) = (Terms::new(), num(1));
    let ln_a = Atom::LnAtom(Rc::new(a.clone()));
    for (m, c) in y.terms() {
        if *a == Atom::E {
            // e^(x·ln 5) = 5^x
            let log =
                m.iter().position(|(b, e)| matches!(b, Atom::Ln(_) | Atom::LnAtom(_)) && e.is(1));
            if let Some(i) = log {
                let mut m = m.clone();
                let base = match m.remove(i).0 {
                    Atom::LnAtom(b) => match &*b {
                        Atom::Int(n) => integer(n.clone())?,
                        b => atom(b.clone()),
                    },
                    Atom::Ln(x) => x,
                    _ => unreachable!("only logarithms were looked for"),
                };
                result = result.mul(&power(&base, &Num::single(m, c.clone()))?)?;
                continue;
            }
        } else if m.iter().any(|(b, e)| *b == ln_a && sign(e) == Ok(-1)) {
            // 2^(ln 5/ln 2) = e^(ln 5)
            let z = Num::single(m.clone(), c.clone()).mul(&atom(ln_a.clone()))?;
            result = result.mul(&exp(&z)?)?;
            continue;
        }
        rest.insert(m.clone(), c.clone());
    }
    if !rest.is_empty() {
        let part = make_term(one, vec![(a.clone(), Num::from_terms(rest))])?;
        result = result.mul(&part)?;
    }
    Ok(result)
}

pub fn exp(x: &Num) -> R<Num> {
    atom_power(&Atom::E, x)
}

pub fn root(x: &Num, n: &Num) -> R<Num> {
    if n.int().is_some_and(|n| n.is_odd()) && sign(x)? < 0 {
        return Ok(power(&x.neg(), &reciprocal(n)?)?.neg());
    }
    power(x, &reciprocal(n)?)
}

pub fn sqrt(x: &Num) -> R<Num> {
    if sign(x)? < 0 {
        return fail("Not a real number: the square root of a negative number");
    }
    power(x, &half())
}

fn ln_rational(c: &Rational) -> R<Num> {
    let mut total = Num::zero();
    for (part, s) in [(c.numer(), 1), (c.denom(), -1)] {
        if *part > 1 {
            for (p, k) in factorize(part, FEW_TRIES).0 {
                let log = atom(Atom::LnAtom(Rc::new(Atom::Int(p))));
                total = total.add(&num(i64::from(k) * s).mul(&log)?)?;
            }
        }
    }
    Ok(total)
}

fn ln_of_atom(a: &Atom) -> Num {
    match a {
        Atom::E => num(1),
        Atom::Sum(x) => atom(Atom::Ln(x.clone())),
        Atom::Int(_) | Atom::Pi | Atom::Fact(_) => atom(Atom::LnAtom(Rc::new(a.clone()))),
        _ => atom(Atom::Ln(atom(a.clone()))),
    }
}

pub fn ln(x: &Num) -> R<Num> {
    match sign(x)? {
        0 => return fail("Undefined: the logarithm of 0"),
        -1 => return fail("Not a real number: the logarithm of a negative number"),
        _ => (),
    }
    if let Some((m, c)) = x.term()
        && all_positive(m)?
    {
        let mut total = ln_rational(c)?;
        for (a, e) in m {
            total = total.add(&e.mul(&ln_of_atom(a))?)?;
        }
        return Ok(total);
    }
    Ok(atom(Atom::Ln(x.clone())))
}

pub fn factorial(n: &Num) -> R<Num> {
    let negative = "Undefined: the factorial of a negative number";
    if let Some(k) = n.int() {
        return match k.to_u32() {
            _ if k < 0 => fail(negative),
            Some(k @ 0..=20_000) => integer(Integer::from(Integer::factorial(k))),
            _ => Ok(atom(Atom::Fact(n.clone()))),
        };
    }
    if n.is_rat() || !is_whole(n) {
        return fail("Factorials are of whole numbers");
    }
    if sign(n)? < 0 {
        return fail(negative);
    }
    Ok(atom(Atom::Fact(n.clone())))
}

fn fits(count: &Integer, of: &Integer) -> Option<u32> {
    count
        .to_u32()
        .filter(|k| u64::from(*k) * u64::from(of.significant_bits()) <= u64::from(MAX_BITS))
}

pub fn binomial(n: &Num, k: &Num) -> R<Num> {
    let (a, b) = (n.int(), k.int());
    if (a.is_none() || b.is_none()) && !(is_whole(n) && is_whole(k)) {
        return fail("C(n, k) is of whole numbers");
    }
    let through_factorials =
        |k: &Num| factorial(n)?.div(&factorial(k)?.mul(&factorial(&n.sub(k)?)?)?);
    let Some(b) = b.filter(|b| a.is_some() || *b <= 60) else {
        return through_factorials(k);
    };
    if b < 0 {
        return Ok(Num::zero());
    }
    if let Some(a) = a
        && a >= 0
    {
        if a < b {
            return Ok(Num::zero());
        }
        let b = b.clone().min(Integer::from(&a - &b));
        return match fits(&b, &a) {
            Some(k) => integer(a.binomial(k)),
            None => through_factorials(&integer(b)?),
        };
    }
    let mut result = num(1);
    for i in 0..b.to_u32().unwrap_or(0) {
        let i = i64::from(i);
        result = result.mul(&n.sub(&num(i))?)?.mul(&small(Rational::from((1, i + 1))))?;
    }
    Ok(result)
}

pub fn permutations(n: &Num, k: &Num) -> R<Num> {
    let (Some(a), Some(b)) = (n.int().filter(|a| *a >= 0), k.int().filter(|b| *b >= 0)) else {
        return fail("P(n, k) is of whole numbers, from 0");
    };
    if b > a {
        return Ok(Num::zero());
    }
    if let Some(k) = fits(&b, &a) {
        let mut result = Integer::from(1);
        for i in 0..k {
            result *= Integer::from(&a - i);
        }
        return integer(result);
    }
    factorial(n)?.div(&factorial(&n.sub(k)?)?)
}

// ---- trigonometry

/// sin of 0, 15, ... 90 degrees
fn sines() -> R<Vec<Num>> {
    remember!((), () => Vec<Num>, {
        let (r2, r3) = (power(&num(2), &half())?, power(&num(3), &half())?);
        let r6 = r2.mul(&r3)?;
        Ok(vec![
            Num::zero(),
            r6.sub(&r2)?.div(&num(4))?,
            half(),
            r2.div(&num(2))?,
            r3.div(&num(2))?,
            r6.add(&r2)?.div(&num(4))?,
            num(1),
        ])
    })
}

/// c and the rest, of x = c·π + rest
fn turns(x: &Num) -> (Rational, Num) {
    let mut rest = x.terms().clone();
    let c = rest.remove(&vec![(Atom::Pi, num(1))]).unwrap_or_default();
    (c, Num::from_terms(rest))
}

/// sin(k·15°)
fn sine(k: i64) -> R<Num> {
    let k = k.rem_euclid(24);
    if k >= 12 {
        return Ok(sine(k - 12)?.neg());
    }
    Ok(sines()?[if k <= 6 { k } else { 12 - k } as usize].clone())
}

/// c·12 modulo 24, if it's whole
fn twelfths(c: &Rational) -> Option<i64> {
    let k = Rational::from(c * 12);
    if *k.denom() != 1 {
        return None;
    }
    Integer::from(k.numer().rem_euc(24)).to_i64()
}

/// c modulo 2
fn modulo_turn(c: Rational) -> Rational {
    let turns = floor_rational(&Rational::from(&c / 2)) * 2u32;
    c - turns
}

fn times_pi(c: Rational) -> R<Num> {
    small(c).mul(&pi())
}

pub fn sin(x: &Num) -> R<Num> {
    let (c, rest) = turns(x);
    if rest.is_zero()
        && let Some(k) = twelfths(&c)
    {
        return sine(k);
    }
    let c = modulo_turn(c);
    if c >= 1 {
        return Ok(sin(&rest.add(&times_pi(c - 1u32)?)?)?.neg());
    }
    if rest.is_zero() && Rational::from(&c * 2) > 1 {
        return sin(&times_pi(1u32 - c)?);
    }
    if c == 0 && is_negative(&rest) {
        return Ok(sin(&rest.neg())?.neg());
    }
    Ok(atom(Atom::Sin(rest.add(&times_pi(c)?)?)))
}

pub fn cos(x: &Num) -> R<Num> {
    let (c, mut rest) = turns(x);
    if rest.is_zero()
        && let Some(k) = twelfths(&c)
    {
        return sine(k + 6);
    }
    let c = modulo_turn(c);
    if c >= 1 {
        return Ok(cos(&rest.add(&times_pi(c - 1u32)?)?)?.neg());
    }
    if rest.is_zero() && Rational::from(&c * 2) > 1 {
        return Ok(cos(&times_pi(1u32 - c)?)?.neg());
    }
    if c == 0 && is_negative(&rest) {
        rest = rest.neg();
    }
    Ok(atom(Atom::Cos(rest.add(&times_pi(c)?)?)))
}

pub fn tan(x: &Num) -> R<Num> {
    let c = cos(x)?;
    if c.is_zero() {
        return fail("Undefined: the tangent of a right angle");
    }
    sin(x)?.div(&c)
}

pub fn asin(x: &Num) -> R<Num> {
    let outside = |s: R<i32>| match s {
        Err(Fail::Undecided) => Ok(false),
        s => s.map(|s| s > 0),
    };
    if outside(compare(x, &num(1)))? || outside(compare(&num(-1), x))? {
        return fail("Not a real number: sines and cosines are between -1 and 1");
    }
    for (k, s) in sines()?.into_iter().enumerate() {
        for (y, d) in [(s.clone(), 1), (s.neg(), -1)] {
            if *x == y {
                return times_pi(Rational::from((k as i64 * d, 12)));
            }
        }
    }
    if is_negative(x) {
        return Ok(asin(&x.neg())?.neg());
    }
    Ok(atom(Atom::Asin(x.clone())))
}

pub fn acos(x: &Num) -> R<Num> {
    times_pi(Rational::from((1, 2)))?.sub(&asin(x)?)
}

pub fn atan(x: &Num) -> R<Num> {
    for k in 0..6 {
        let y = sine(k)?.div(&sine(k + 6)?)?;
        for (y, d) in [(y.clone(), 1), (y.neg(), -1)] {
            if *x == y {
                return times_pi(Rational::from((k * d, 12)));
            }
        }
    }
    if is_negative(x) {
        return Ok(atan(&x.neg())?.neg());
    }
    Ok(atom(Atom::Atan(x.clone())))
}

// ---- whole numbers, also those that aren't written out

/// x modulo m, without writing x out. Fails as NotWhole if x isn't a whole
/// number, or if that isn't known
pub fn residue(x: &Num, m: &Integer) -> R<Integer> {
    if let Some(n) = x.int() {
        return Ok(n.rem_euc(m));
    }
    remember!((x.clone(), m.clone()), (Num, Integer) => Integer, {
        let terms: Vec<_> = x.terms().iter().map(|(m, c)| without_divisors(m, c)).collect::<R<_>>()?;
        let mut common = Integer::from(1);
        for (_, c) in &terms {
            common.lcm_mut(c.denom());
        }
        if common.significant_bits() + m.significant_bits() > MAX_BITS {
            return Err(Fail::NotWhole);
        }
        let big = Integer::from(m * &common);
        let mut total = Integer::new();
        for (mono, c) in &terms {
            let mut part = Integer::from(&common / c.denom()) * c.numer();
            part = part.rem_euc(&big);
            for (a, e) in mono {
                part *= match a {
                    Atom::Int(n) => power_modulo(n, e, &big)?,
                    Atom::Fact(n) => factorial_modulo(n, e, &big)?,
                    _ => return Err(Fail::NotWhole),
                };
                part %= &big;
            }
            total += part;
        }
        if !total.is_divisible(&common) {
            return Err(Fail::NotWhole);
        }
        Ok((total / common).rem_euc(m))
    })
}

/// The term with its huge powers divided by what its fraction divides them by
fn without_divisors(m: &Mono, c: &Rational) -> R<(Mono, Rational)> {
    let (mut m, mut c) = (m.clone(), c.clone());
    for (a, e) in &mut m {
        if let Atom::Int(n) = a
            && !e.is_rat()
            && *c.denom() != 1
        {
            let (numer, mut denom) = c.into_numer_denom();
            let count = denom.remove_factor_mut(n);
            c = Rational::from((numer, denom));
            *e = e.sub(&num(i64::from(count)))?;
        }
    }
    Ok((m, c))
}

fn power_modulo(a: &Integer, e: &Num, m: &Integer) -> R<Integer> {
    if let Some(n) = e.int() {
        if n < 0 {
            return Err(Fail::NotWhole);
        }
        return a.clone().pow_mod(&n, m).map_err(|_| Fail::NotWhole);
    }
    if e.is_rat() || sign(e)? < 0 {
        return Err(Fail::NotWhole);
    }
    if *m == 1 {
        residue(e, m)?;
        return Ok(Integer::new());
    }
    // a^e = a^(e mod phi + phi), as e is larger than log2(m) (Euler)
    let (factors, complete) = factorize(m, FEW_TRIES);
    if !complete {
        return fail("This needs the factors of a number that is too hard to factor");
    }
    let phi = totient(&factors);
    let e = residue(e, &phi)? + phi;
    a.clone().pow_mod(&e, m).map_err(|_| Fail::NotWhole)
}

fn factorial_modulo(n: &Num, e: &Num, m: &Integer) -> R<Integer> {
    let e = e.int().filter(|e| *e >= 0).ok_or(Fail::NotWhole)?;
    let Some(n) = n.int() else {
        // m is one of the factors that are multiplied
        return if sign(&n.sub(&integer(m.clone())?)?)? >= 0 {
            Ok(Integer::new())
        } else {
            Err(Fail::NotWhole)
        };
    };
    if *m <= n {
        return Ok(Integer::new());
    }
    let (factors, complete) = factorize(m, FEW_TRIES);
    // n! has p as often as n//p + n//p² + ...
    let divides = factors.iter().all(|(p, k)| {
        let (mut count, mut q) = (Integer::new(), n.clone());
        while q != 0 && count < *k {
            q /= p;
            count += &q;
        }
        count >= *k
    });
    if complete && divides {
        return Ok(Integer::new());
    }
    let Some(n @ 0..=3_000_000) = n.to_u32() else {
        return fail("Working out this factorial's remainder takes too long");
    };
    let mut result = Integer::from(1);
    for i in 2..=n {
        result *= i;
        result %= m;
    }
    result.pow_mod(&e, m).map_err(|_| Fail::NotWhole)
}

/// Whether x is known to be a whole number
pub fn is_whole(x: &Num) -> bool {
    residue(x, &Integer::from(1)).is_ok()
}

pub fn floor(x: &Num) -> R<Num> {
    if let Some(r) = x.rat() {
        return integer(floor_rational(&r));
    }
    if is_whole(x) {
        return Ok(x.clone());
    }
    let mut prec = 30;
    while prec <= 4 * MAX_PREC {
        let now = prec;
        prec *= 2;
        let (low, high) = match interval(x, now) {
            Err(Fail::Vague) => continue,
            Err(Fail::Huge) => break,
            a => a?,
        };
        let limit = 10_000;
        let (Some(a), Some(b)) = (iv::floor(&low, limit), iv::floor(&high, limit)) else { break };
        if a == b {
            return integer(a);
        }
        if Integer::from(&b - &a) == 1 && now > 2 * MAX_PREC {
            return fail(format!(
                "Can't tell on which side of {} this is",
                if b.significant_bits() < 67 { b.to_string() } else { "a whole number".into() }
            ));
        }
    }
    fail("This is too large to find its whole part")
}

/// The remainder, with the sign of y, as x - y·floor(x/y)
pub fn modulo(x: &Num, y: &Num) -> R<Num> {
    if y.is_zero() {
        return fail("Undefined: division by zero");
    }
    if let (Some(a), Some(b)) = (x.rat(), y.rat()) {
        let q = floor_rational(&Rational::from(&a / &b));
        return rational(a - b * q);
    }
    if let Some(n) = y.int() {
        match residue(x, &n.clone().abs()) {
            Ok(r) if n < 0 && r != 0 => return integer(r + n),
            Ok(r) => return integer(r),
            Err(Fail::NotWhole) => (),
            Err(other) => return Err(other),
        }
    }
    x.sub(&y.mul(&floor(&x.div(y)?)?)?)
}

pub fn gcd(x: &Num, y: &Num) -> R<Num> {
    let (small, big) = match (x.int(), y.int()) {
        (Some(a), Some(b)) => return integer(a.gcd(&b)),
        (Some(a), None) => (a, y),
        (None, Some(b)) => (b, x),
        (None, None) => {
            return fail("One of the numbers has to be a whole number that can be written out");
        }
    };
    if small == 0 {
        return Ok(big.clone());
    }
    match residue(big, &small.clone().abs()) {
        Ok(r) => integer(r.gcd(&small)),
        Err(Fail::NotWhole) => fail("gcd and lcm are of whole numbers"),
        Err(other) => Err(other),
    }
}
