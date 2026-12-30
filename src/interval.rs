// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Interval arithmetic on MPFR's floating point numbers.
//!
//! An interval is a pair (low, high) that certainly contains the real number.
//! The digits on which both ends agree are right, so the calculator never
//! shows a digit that rounding made up. When they don't agree on enough
//! digits, the caller tries again with a higher precision.
//!
//! Precisions are in decimal digits.

use crate::fail::{Fail, R};
use gmp_mpfr_sys::mpfr;
use rug::float::{Constant, Round, Special};
use rug::ops::{AssignRound, Pow};
use rug::{Assign, Float, Integer, Rational};
use std::cmp::Ordering;

pub type Interval = (Float, Float);

/// Numbers from 10^±EXP_LIMIT on are described by their logarithm instead
const EXP_LIMIT: f64 = 1e17;
/// sin and cos of numbers with more bits than this aren't worked out
const TRIG_BITS: i64 = 10_000;

/// Each thread that calculates calls this first: it makes room for exponents
/// up to about 10^18
pub fn init() {
    // SAFETY: these set limits of the current thread, to values that MPFR
    // itself says are allowed
    unsafe {
        mpfr::set_emax(mpfr::get_emax_max());
        mpfr::set_emin(mpfr::get_emin_min());
    }
}

fn bits(prec: u32) -> u32 {
    (f64::from(prec) * 3.3220) as u32 + 10
}

fn down<T>(b: u32, value: T) -> Float
where
    Float: AssignRound<T, Round = Round, Ordering = Ordering>,
{
    Float::with_val_round(b, value, Round::Down).0
}

fn up<T>(b: u32, value: T) -> Float
where
    Float: AssignRound<T, Round = Round, Ordering = Ordering>,
{
    Float::with_val_round(b, value, Round::Up).0
}

/// The exponent of 2, for a number that isn't 0. (Float::get_exp is of 32 bits)
pub fn exponent(f: &Float) -> i64 {
    // SAFETY: only reads the number
    if f.is_zero() { i64::MIN / 4 } else { unsafe { mpfr::get_exp(f.as_raw()) as i64 } }
}

/// The exponent of 2 of the largest size in the interval
pub fn size(a: &Interval) -> i64 {
    exponent(&a.0).max(exponent(&a.1))
}

pub fn point(value: i32) -> Interval {
    (Float::with_val(32, value), Float::with_val(32, value))
}

pub fn unit_range() -> Interval {
    (Float::with_val(32, -1), Float::with_val(32, 1))
}

/// 10^-EXP_LIMIT, about
pub fn tiny() -> Float {
    let e = Integer::from(-(EXP_LIMIT as i64));
    up(64, Float::with_val(64, 10).pow(&e))
}

/// Whether the interval says no more than that the number is tiny
pub fn is_tiny(a: &Interval) -> bool {
    size(a) < -((EXP_LIMIT * std::f64::consts::LOG2_10) as i64)
}

fn finite(a: Interval) -> R<Interval> {
    if a.0.is_finite() && a.1.is_finite() { Ok(a) } else { Err(Fail::Huge) }
}

pub fn from_rational(r: &Rational, prec: u32) -> Interval {
    let b = bits(prec);
    (down(b, r), up(b, r))
}

pub fn from_integer(n: &Integer, prec: u32) -> Interval {
    let b = bits(prec);
    (down(b, n), up(b, n))
}

pub fn add(a: &Interval, b: &Interval, prec: u32) -> R<Interval> {
    let p = bits(prec);
    finite((down(p, &a.0 + &b.0), up(p, &a.1 + &b.1)))
}

pub fn mul(a: &Interval, b: &Interval, prec: u32) -> R<Interval> {
    let p = bits(prec);
    if !a.0.is_sign_negative() && !b.0.is_sign_negative() {
        return finite((down(p, &a.0 * &b.0), up(p, &a.1 * &b.1)));
    }
    let pairs = [(&a.0, &b.0), (&a.0, &b.1), (&a.1, &b.0), (&a.1, &b.1)];
    let mut low = down(p, pairs[0].0 * pairs[0].1);
    let mut high = up(p, pairs[0].0 * pairs[0].1);
    for (x, y) in &pairs[1..] {
        low.min_mut(&down(p, *x * *y));
        high.max_mut(&up(p, *x * *y));
    }
    finite((low, high))
}

/// Fails as Vague if the interval contains 0
pub fn inv(a: &Interval, prec: u32) -> R<Interval> {
    if a.0 <= 0 && a.1 >= 0 {
        return Err(Fail::Vague);
    }
    let p = bits(prec);
    finite((down(p, 1 / &a.1), up(p, 1 / &a.0)))
}

/// Fails as Vague if some of the interval isn't above 0
pub fn ln(a: &Interval, prec: u32) -> R<Interval> {
    if a.0 <= 0 {
        return Err(Fail::Vague);
    }
    let p = bits(prec);
    Ok((down(p, a.0.ln_ref()), up(p, a.1.ln_ref())))
}

pub fn exp(a: &Interval, prec: u32) -> R<Interval> {
    if a.1 > 2.0 * EXP_LIMIT {
        return Err(Fail::Huge);
    }
    if a.1 < -2.0 * EXP_LIMIT {
        return Ok((Float::new(32), tiny()));
    }
    let p = bits(prec);
    let low = if a.0 < -2.0 * EXP_LIMIT { Float::new(32) } else { down(p, a.0.exp_ref()) };
    finite((low, up(p, a.1.exp_ref())))
}

/// a^n for a small integer n
pub fn int_power(a: &Interval, n: i32, prec: u32) -> R<Interval> {
    if n < 0 {
        return inv(&int_power(a, -n, prec)?, prec);
    }
    let mut result = point(1);
    for _ in 0..n {
        result = mul(&result, a, prec)?;
    }
    if n % 2 == 0 && result.0 < 0 {
        result.0.assign(Special::Zero);
    }
    Ok(result)
}

pub fn pi(prec: u32) -> Interval {
    let p = bits(prec);
    (down(p, Constant::Pi), up(p, Constant::Pi))
}

fn wave(a: &Interval, prec: u32, cosine: bool) -> Interval {
    let digits = size(a).max(0);
    let p = bits(prec);
    if digits > TRIG_BITS || up(64, &a.1 - &a.0) > 1 {
        return unit_range();
    }
    // they are never steeper than 1, so the result is as far off as the
    // interval's middle is from its ends
    let mut middle = Float::with_val(p + digits as u32 + 10, &a.0 + &a.1);
    middle /= 2;
    let mut radius = up(64, &a.1 - &middle);
    radius.max_mut(&up(64, &middle - &a.0));
    let (low, high) = if cosine {
        (down(p, middle.cos_ref()), up(p, middle.cos_ref()))
    } else {
        (down(p, middle.sin_ref()), up(p, middle.sin_ref()))
    };
    let mut low = down(p, &low - &radius);
    let mut high = up(p, &high + &radius);
    low.max_mut(&Float::with_val(32, -1));
    high.min_mut(&Float::with_val(32, 1));
    (low, high)
}

pub fn sin(a: &Interval, prec: u32) -> Interval {
    wave(a, prec, false)
}

pub fn cos(a: &Interval, prec: u32) -> Interval {
    wave(a, prec, true)
}

pub fn atan(a: &Interval, prec: u32) -> Interval {
    let p = bits(prec);
    (down(p, a.0.atan_ref()), up(p, a.1.atan_ref()))
}

/// The arctangent of a number that is too large for an interval
pub fn atan_of_huge(sign: i32, prec: u32) -> Interval {
    let v = Float::with_val(32, Float::i_exp(sign, 40_000));
    atan(&(v.clone(), v), prec)
}

pub fn asin(a: &Interval, prec: u32) -> Interval {
    let p = bits(prec);
    // the number itself is known to be from -1 to 1
    let within = |x: &Float| {
        let mut x = x.clone();
        x.max_mut(&Float::with_val(32, -1));
        x.min_mut(&Float::with_val(32, 1));
        x
    };
    (down(p, within(&a.0).asin_ref()), up(p, within(&a.1).asin_ref()))
}

/// ln(n!), for n of at least 2, from where on it only grows
pub fn ln_factorial(a: &Interval, prec: u32) -> R<Interval> {
    let p = bits(prec);
    let mut low = down(p, &a.0 + 1u32);
    let mut high = up(p, &a.1 + 1u32);
    low.ln_gamma_round(Round::Down);
    high.ln_gamma_round(Round::Up);
    finite((low, high))
}

/// Rounded down, if the number has less than `limit` bits
pub fn floor(f: &Float, limit: i64) -> Option<Integer> {
    if exponent(f) > limit {
        return None;
    }
    f.to_integer_round(Round::Down).map(|(n, _)| n)
}

/// A number's first digits, d.ddd·10^exp
#[derive(Clone, Debug, PartialEq)]
pub struct Decimal {
    pub negative: bool,
    pub digits: String,
    pub exp: i64,
}

fn round(f: &Float, digits: usize) -> Decimal {
    if f.is_zero() {
        return Decimal { negative: false, digits: "0".into(), exp: 0 };
    }
    let (negative, digits, exp) = f.to_sign_string_exp(10, Some(digits));
    // it takes the number as 0.ddd·10^exp
    Decimal { negative, digits, exp: i64::from(exp.unwrap_or(1)) - 1 }
}

/// The number rounded to so many digits, or None if the interval's ends don't
/// round to the same
pub fn decimal(a: &Interval, digits: usize) -> R<Option<Decimal>> {
    let e = size(a);
    if a.0.is_zero() != a.1.is_zero() || (exponent(&a.0) - exponent(&a.1)).abs() > 1 {
        return Ok(None);
    }
    if a.0.is_zero() || e.abs() < 1 << 20 {
        let (x, y) = (round(&a.0, digits), round(&a.1, digits));
        return Ok((x == y).then_some(x));
    }
    // divided by a power of 10 first, as writing out such a number is slow
    let shift = (e as f64 * std::f64::consts::LOG10_2) as i64;
    let prec = digits as u32 + 25;
    let p = bits(prec);
    let ten = Float::with_val(32, 10);
    let n = Integer::from(shift);
    let power = (down(p, (&ten).pow(&n)), up(p, (&ten).pow(&n)));
    let a = mul(a, &inv(&power, prec)?, prec)?;
    let (mut x, y) = (round(&a.0, digits), round(&a.1, digits));
    if x != y {
        return Ok(None);
    }
    x.exp += shift;
    Ok(Some(x))
}

/// A fraction rounded to so many digits, of two that are as near the even one
pub fn decimal_of(r: &Rational, digits: usize) -> Decimal {
    let ten = |n: i64| Integer::from(Integer::u_pow_u(10, n as u32));
    if *r == 0 {
        return Decimal { negative: false, digits: "0".into(), exp: 0 };
    }
    let size = r.clone().abs();
    let two =
        i64::from(size.numer().significant_bits()) - i64::from(size.denom().significant_bits());
    let mut exp = (two as f64 * std::f64::consts::LOG10_2).floor() as i64;
    let places = digits as i64;
    loop {
        let shift = places - 1 - exp;
        let scaled = if shift < 0 {
            Rational::from(&size / ten(-shift))
        } else {
            Rational::from(&size * ten(shift))
        };
        if scaled < ten(places - 1) {
            exp -= 1;
        } else if scaled >= ten(places) {
            exp += 1;
        } else {
            let digits = round_even(scaled).to_string();
            // 9.99… may have become 10
            exp += i64::from(digits.len() as i64 > places);
            return Decimal { negative: *r < 0, digits, exp };
        }
    }
}

/// The nearest integer, of two the even one. Of a number from 0
pub fn round_even(r: Rational) -> Integer {
    let (top, bottom) = r.into_numer_denom();
    let (n, rest) = top.div_rem(bottom.clone());
    let up = match Integer::from(&rest * 2).cmp(&bottom) {
        Ordering::Less => false,
        Ordering::Equal => n.is_odd(),
        Ordering::Greater => true,
    };
    n + u32::from(up)
}
