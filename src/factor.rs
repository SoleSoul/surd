// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Primes and factors of integers.

use rug::ops::Pow;
use rug::{Assign, Integer};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

pub type Factors = BTreeMap<Integer, u32>;

pub const FEW_TRIES: u32 = 30_000;
pub const MANY_TRIES: u32 = 3_000_000;

pub fn small_primes() -> &'static [u32] {
    static PRIMES: OnceLock<Vec<u32>> = OnceLock::new();
    PRIMES.get_or_init(|| {
        (2..2000).filter(|p| (2..).take_while(|q| q * q <= *p).all(|q| p % q != 0)).collect()
    })
}

/// 3·10^24, up to which is_prime is certain
pub fn certain_limit() -> Integer {
    Integer::from(3) * Integer::from(10).pow(24)
}

/// Certain up to 3·10^24, and beyond that wrong less often than the computer
/// is (every composite passes a round at most 1 time in 4)
pub fn is_prime(n: &Integer) -> bool {
    if *n < 2 {
        return false;
    }
    let primes = small_primes();
    for p in &primes[..50] {
        if n.is_divisible_u(*p) {
            return *n == *p;
        }
    }
    let last = Integer::from(n - 1);
    let twos = last.find_one(0).unwrap_or(0);
    let odd = Integer::from(&last >> twos);
    let rounds = if *n < certain_limit() { 13 } else { 40 };
    'bases: for a in &primes[..rounds] {
        let Ok(mut x) = Integer::from(*a).pow_mod(&odd, n) else { return false };
        if x == 1 || x == last {
            continue;
        }
        for _ in 1..twos {
            x.square_mut();
            x %= n;
            if x == last {
                continue 'bases;
            }
        }
        return false;
    }
    true
}

/// A factor of n by Pollard's rho (Brent's version)
fn rho(n: &Integer, tries: u32) -> Option<Integer> {
    let mut tries = i64::from(tries);
    let step = |y: &mut Integer, c: u32| {
        y.square_mut();
        *y += c;
        *y %= n;
    };
    for c in [1, 3, 5] {
        let (mut y, mut g, mut q) = (Integer::from(2), Integer::from(1), Integer::from(1));
        let (mut x, mut saved, mut diff) = (Integer::new(), Integer::new(), Integer::new());
        let mut r = 1u64;
        while g == 1 {
            x.assign(&y);
            for _ in 0..r {
                step(&mut y, c);
            }
            let mut k = 0;
            while k < r && g == 1 {
                saved.assign(&y);
                for _ in 0..128.min(r - k) {
                    step(&mut y, c);
                    diff.assign(&x - &y);
                    diff.abs_mut();
                    q *= &diff;
                    q %= n;
                }
                g.assign(q.gcd_ref(n));
                k += 128;
                tries -= 128;
                if tries < 0 {
                    return None;
                }
            }
            r *= 2;
        }
        if g == *n {
            g.assign(1);
            while g == 1 {
                step(&mut saved, c);
                diff.assign(&x - &saved);
                diff.abs_mut();
                g.assign(diff.gcd_ref(n));
            }
        }
        if g != *n {
            return Some(g);
        }
    }
    None
}

fn split(mut n: Integer, tries: u32) -> (Factors, bool) {
    let (mut found, mut complete) = (Factors::new(), true);
    let primes = small_primes();
    for p in primes {
        if n.is_divisible_u(*p) {
            let p = Integer::from(*p);
            let k = n.remove_factor_mut(&p);
            *found.entry(p).or_default() += k;
        }
        if n < u64::from(*p) * u64::from(*p) {
            break;
        }
    }
    let last = u64::from(primes[primes.len() - 1]);
    let mut todo = if n > 1 { vec![(n, 1)] } else { vec![] };
    while let Some((n, k)) = todo.pop() {
        let size = n.significant_bits();
        if n < last * last || size < 5000 && is_prime(&n) {
            *found.entry(n).or_default() += k;
            continue;
        }
        if size < 5000 {
            if let Some((root, e)) = [2, 3, 5, 7].into_iter().find_map(|e| {
                let root = Integer::from(n.root_ref(e));
                (Integer::from((&root).pow(e)) == n).then_some((root, e))
            }) {
                todo.push((root, k * e));
                continue;
            }
            if size < 1000
                && let Some(d) = rho(&n, tries)
            {
                todo.push((Integer::from(&n / &d), k));
                todo.push((d, k));
                continue;
            }
        }
        *found.entry(n).or_default() += k;
        complete = false;
    }
    (found, complete)
}

/// {factor: exponent} of n >= 1, and whether all of them are primes
pub fn factorize(n: &Integer, tries: u32) -> (Factors, bool) {
    type Known = HashMap<(Integer, u32), (Factors, bool)>;
    thread_local!(static KNOWN: RefCell<Known> = RefCell::default());
    let key = (n.clone(), tries);
    if let Some(known) = KNOWN.with_borrow(|k| k.get(&key).cloned()) {
        return known;
    }
    let result = split(n.clone(), tries);
    KNOWN.with_borrow_mut(|k| {
        if k.len() > 1000 {
            k.clear();
        }
        k.insert(key, result.clone());
    });
    result
}

/// Euler's totient, from the factors
pub fn totient(factors: &Factors) -> Integer {
    let mut phi = Integer::from(1);
    for (p, k) in factors {
        phi *= Integer::from(p - 1) * Integer::from(p.pow(k - 1));
    }
    phi
}
