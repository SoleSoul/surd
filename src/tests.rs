// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of what is calculated, without the window.

use crate::evaluate::{Context, Value, evaluate};
use crate::exact::{self as x, Num};
use crate::fail::R;
use crate::interval;
use crate::show::plain;
use crate::worker::{from_text, to_text, work};
use rug::ops::{Pow, RemRounding};
use rug::{Integer, Rational};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Runs a test with the stack that calculations have
fn calculating(f: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(256 << 20).spawn(|| {
        interval::init();
        f();
    });
    if let Err(panic) = thread.unwrap().join() {
        std::panic::resume_unwind(panic);
    }
}

/// The result's lines, as text that can be typed again
fn lines_of(text: &str, degrees: bool, digits: usize) -> Vec<String> {
    match work(text, degrees, digits, HashMap::new()) {
        Ok(worked) => worked
            .shown
            .lines
            .iter()
            .map(|l| format!("{} {}", l.label, plain(&l.pieces)).trim().to_string())
            .collect(),
        Err(why) => vec![format!("error: {why}")],
    }
}

fn number(text: &str) -> R<Num> {
    evaluate(text, &mut Context::default())?.1.number()
}

/// A formula, and a line that has to be in its result
const KNOWN: &[(&str, &str)] = &[
    ("0.1+0.2", "= 0.3"),
    ("0.1+0.2=0.3", "True"),
    ("1/3*3", "= 1"),
    ("1/7", "= 0.(142857)"),
    ("1/6", "= 0.1(6)"),
    ("2^53+1", "= 9007199254740993"),
    ("1e30+1-1e30", "= 1"),
    ("sqrt(8)", "= 2√2"),
    ("√2*√8", "= 4"),
    ("(1+√5)/2 = φ", "True"),
    ("1/(1+√2)", "= √2 - 1"),
    ("ln(e^5)", "= 5"),
    ("ln 20", "≈ 2.9957322735539909934"),
    ("e^(2ln 3)", "= 9"),
    ("log(1000)", "= 3"),
    ("log2 1024", "= 10"),
    ("log(1/8, 2)", "= -3"),
    ("log(5)+log(2)", "= 1"),
    ("10^log(5)", "= 5"),
    ("log2(20)", "= log_2(5) + 2"),
    ("sin(π/6)", "= 0.5"),
    ("sin 15°", "= (√6 - √2)/4"),
    ("cos(π)", "= -1"),
    ("tan(π/4)", "= 1"),
    ("atan(1)", "= π/4"),
    ("asin(1/2)*6", "= π"),
    ("sin(10^22)", "≈ -0.85220084976718880177"),
    ("π", "≈ 3.1415926535897932385"),
    ("e^(π*√163)", "≈ 262537412640768744"),
    ("-2^2", "= -4"),
    ("2^3^2", "= 512"),
    ("2^-1", "= 0.5"),
    ("1/2π", "= π/2"),
    ("5!=120", "True"),
    ("50%", "= 0.5"),
    ("17 % 5", "= 2"),
    ("-7 mod 3", "= 2"),
    ("7 mod -3", "= -2"),
    ("round(2.675, 2)", "= 2.68"),
    ("round(-2.5)", "= -3"),
    ("floor(-1.5)", "= -2"),
    ("trunc(-1.5)", "= -1"),
    ("2^1000000000", "≈ 4.6129760011690693931×10^301029995"),
    ("(10^9)!", "≈ 9.9046265792229937373×10^8565705522"),
    ("10^10^100", "≈ 10^10^100"),
    ("9^9^9^9", "≈ 10^(4.08534857908×10^369693099)"),
    ("e^(10^20)", "≈ 10^(4.34294481903×10^19)"),
    ("2^(10^9+1)-2^(10^9)=2^(10^9)", "True"),
    ("2^(10^9)/2^(10^9-3)", "= 8"),
    ("(10^9)!/(10^9-1)!", "= 1000000000"),
    ("9^9^9^9 mod 10^10", "= 1045865289"),
    ("7^(10^100) mod 13", "= 9"),
    ("(10^10^9-1)/9 mod 7", "= 5"),
    ("9^9^9^9 > 10^10^100", "True"),
    ("(10^9)! < (10^9)^(10^9)", "True"),
    ("gcd(2^(10^9), 10^20)", "= 1048576"),
    ("2^(10^20) >> (10^20-5)", "= 32"),
    ("ln(2^(10^12))/ln(2)", "= 1000000000000"),
    ("fib(10^9)", "≈ 7.9523178745546834678×10^208987639"),
    ("sum(k, 1, 10^100, k)", "≈ 5×10^199"),
    ("sum(k, 1, 100, k^2)", "= 338350"),
    ("sum(k, 0, 10^9, 2^k) = 2^(10^9+1)-1", "True"),
    ("sum(k, 0, inf, 1/2^k)", "= 2"),
    ("prod(k, 1, 5, 2k)", "= 3840"),
    ("C(52, 5)", "= 2598960"),
    ("e^π > π^e", "True"),
    ("0xFF & 0b1010", "= 10"),
    ("5 xor 3", "= 6"),
    ("~5", "= -6"),
    ("1 << 10", "= 1024"),
    ("-5 >> 1", "= -3"),
    ("int(2^31, 32)", "= -2147483648"),
    ("uint(-1, 8)", "= 255"),
    ("hex(48879)", "= 0xBEEF"),
    ("base(35, 36)", "= Z_36"),
    ("popcount(255)", "= 8"),
    ("modinv(3, 11)", "= 4"),
    ("phi(36)", "= 12"),
    ("factor(360)", "= 2^3 · 3^2 · 5"),
    ("isprime(2^61-1)", "True"),
    ("isprime(561)", "False"),
    ("double(0.1)+double(0.2) = 0.3", "False"),
    ("float32(16777217)", "= 16777216"),
    ("1/0", "error: Undefined: division by zero"),
    ("ln(0)", "error: Undefined: the logarithm of 0"),
    ("tan(π/2)", "error: Undefined: the tangent of a right angle"),
    ("2+", "error: Something is missing at the end"),
    ("2 3", "error: An operator is missing here"),
];

#[test]
fn known_results() {
    calculating(|| {
        let mut wrong = vec![];
        for (text, wanted) in KNOWN {
            let start = Instant::now();
            let got = lines_of(text, false, 20);
            if !got.iter().any(|l| l == wanted) || start.elapsed() > Duration::from_secs(2) {
                wrong.push(format!("{text}: {got:?}, not {wanted}, {:?}", start.elapsed()));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert_eq!(lines_of("sin(30)", true, 20), ["= 0.5"]);
        assert_eq!(lines_of("atan(1)", true, 20), ["= 45"]);
    });
}

#[test]
fn an_equals_sign_may_end_a_formula() {
    calculating(|| {
        for (text, wanted) in [("8=", "= 8"), ("1/4 + 1/4 =", "= 0.5"), ("2 = 2 =", "True")] {
            assert_eq!(lines_of(text, false, 20)[0], wanted, "{text}");
        }
    });
}

#[test]
fn towers_have_a_size() {
    calculating(|| {
        for (text, wanted) in [
            ("2^2^2^100 * ln(2) > 5", "True"),
            ("3^2^2^2^2^100 > 2^2^2^2^2^100", "True"),
            ("ln(2) * 10^10^30 + ln(ln(2)) > 0", "True"),
            ("10^10^10^10^10^100", "≈ 10^10^10^10^10^100"),
        ] {
            assert_eq!(lines_of(text, false, 20).join("|"), wanted, "{text}");
        }
    });
}

#[test]
fn digits_are_rounded_to_the_nearest() {
    calculating(|| {
        for (text, wanted) in [
            ("10^100-6", "≈ 10^100"),
            ("9.99999999995*10^60", "≈ 10^61"),
            ("1799031615/(4*10^99)", "≈ 4.497579038×10^(-91)"),
            ("2^200/3", "≈ 5.356460148×10^59"),
        ] {
            let got = lines_of(text, false, 10);
            assert_eq!(got.last().unwrap(), wanted, "{text}");
        }
    });
}

#[test]
fn a_hundred_digits_of_pi() {
    calculating(|| {
        let pi = "3.14159265358979323846264338327950288419716939937510582097494459\
                  2307816406286208998628034825342117068";
        assert_eq!(lines_of("π", false, 100), [format!("≈ {pi}")]);
    });
}

/// Whatever is typed, there's an answer or a reason in a moment
const HARD: &[&str] = &[
    "(21!)^(10^1000000000-215)",
    "C(9^9^9^9, 68)",
    "sqrt(2)/C((10^9)!, 146)",
    "log2(10.916) >= C(9^9^9^9, 91)",
    "C(2^100000, 281)",
    "10^100-6",
    "9^9^9^9^9^9",
    "(10^10^10)!",
    "((((5!)!)!)!)!",
    "2^2^65536",
    "sin(2^1000000000)",
    "sin(10^500)",
    "sum(k, 1, 10^18, 1/k)",
    "prod(k, 1, 10^30, k)",
    "(1+π)^1000",
    "(√2+√3+√5)^300",
    "10^-(10^30)",
    "e^e^e^e^e",
    "floor(π*10^900)",
    "floor(π*10^100000)",
    "1/3^100000",
    "isprime(10^3000+1)",
    "factor(10^40+1)",
    "9^9^9 mod (10^50+7)",
    "2^(1/10^50)",
    "1e999999999999999999",
    "1e-999999999999",
    "phi(10^80)",
    "fib(300000)",
    "2^(10^18) > 3^(10^17)",
    "100000!",
    "20000!",
    "C(10^12, 10^6)",
    "(-2)^(10^30+1)",
    "log2(10^10^10^10)",
    "1/(2^(10^9)+1)",
    "tanh(10^40)",
    "√(10^10^10+1)",
    "x^2",
    ")",
    "((((",
    "",
    "1..2",
    "$",
    "sum(k,1,10,",
    "ln",
    "2^(2^(2^(2^(2^2))))",
    "(2^(10^9)+3^(10^8))/(2^(10^9)-1)",
    "sin(1)^2+cos(1)^2-1",
    "sin(1)^2+cos(1)^2 = 1",
    "ln(1-1/10^10^10)",
    "10^10^10*0",
    "0^(10^10^10)",
    "mod(π*10^200, 7)",
];

#[test]
fn hard_formulas_end_soon() {
    calculating(|| {
        let mut slow = vec![];
        let long = [
            "9".repeat(5000) + "^2",
            "(".repeat(400) + "1" + &")".repeat(400),
            "√".repeat(5000) + "2",
            "ln ".repeat(5000) + "2",
            "1+".repeat(5000) + "1",
        ];
        for text in HARD.iter().map(ToString::to_string).chain(long) {
            let start = Instant::now();
            let got = lines_of(&text, false, 20);
            assert!(!got.is_empty());
            if start.elapsed() > Duration::from_secs(4) {
                slow.push(format!("{}: {:?}", &text[..text.len().min(60)], start.elapsed()));
            }
        }
        assert!(slow.is_empty(), "{}", slow.join("\n"));
    });
}

/// Numbers that look random, and are the same each time
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// A formula of whole numbers, and its value
fn random_formula(dice: &mut Dice, depth: u64) -> (String, Rational) {
    if depth == 0 {
        let n = dice.below(41);
        return (n.to_string(), Rational::from(n));
    }
    let part = dice.below(depth);
    let (a, x) = random_formula(dice, part);
    let part = dice.below(depth);
    let (b, y) = random_formula(dice, part);
    match dice.below(6) {
        0 if y != 0 => (format!("({a})/({b})"), x / y),
        1 if y != 0 => {
            let q = Integer::from(Rational::from(&x / &y).floor_ref());
            (format!("({a}) mod ({b})"), x - y * q)
        }
        2 if y.is_integer() && y.clone().abs() < 6 && x != 0 => {
            let n = y.numer().to_i32().unwrap();
            (format!("({a})^({b})"), x.pow(n))
        }
        3 => (format!("({a})-({b})"), x - y),
        4 => (format!("({a})*({b})"), x * y),
        _ => (format!("({a})+({b})"), x + y),
    }
}

#[test]
fn fractions_are_exact() {
    calculating(|| {
        let mut dice = Dice(7);
        for _ in 0..3000 {
            let (text, value) = random_formula(&mut dice, 5);
            assert_eq!(number(&text).unwrap().rat(), Some(value), "{text}");
        }
    });
}

const REAL: &[(&str, f64)] = &[
    ("√2", std::f64::consts::SQRT_2),
    ("√12", 3.464_101_615_137_754_4),
    ("π", std::f64::consts::PI),
    ("e", std::f64::consts::E),
    ("ln(2)", std::f64::consts::LN_2),
    ("ln(6)", 1.791_759_469_228_055),
    ("φ", 1.618_033_988_749_895),
    ("2^(1/3)", 1.259_921_049_894_873_2),
    ("sin(1)", 0.841_470_984_807_896_5),
    ("e^√2", 4.113_250_378_782_928),
    ("3", 3.0),
    ("1/7", 1.0 / 7.0),
    ("√(1+√2)", 1.553_773_974_030_037_3),
    ("atan(2)", 1.107_148_717_794_090_4),
    ("cos(π/5)", 0.809_016_994_374_947_5),
];

/// Simplifying doesn't change the value: against floating point, and the
/// exact form that is shown against the value when typed again
#[test]
fn simplifying_keeps_the_value() {
    calculating(|| {
        let mut dice = Dice(3);
        let pick = |dice: &mut Dice| REAL[dice.below(REAL.len() as u64) as usize];
        for _ in 0..1500 {
            let (text, mut wanted) = pick(&mut dice);
            let mut text = text.to_string();
            for _ in 0..=dice.below(3) {
                let (b, y) = pick(&mut dice);
                let op = ["+", "-", "*", "/"][dice.below(4) as usize];
                text = format!("({text}){op}({b})");
                wanted = match op {
                    "+" => wanted + y,
                    "-" => wanted - y,
                    "*" => wanted * y,
                    _ => wanted / y,
                };
            }
            let n = number(&text).unwrap();
            let (low, high) = x::interval(&n, 40).unwrap();
            assert!(low <= high, "{text}");
            let near = (low.to_f64() - wanted).abs() <= 1e-9 * wanted.abs().max(1.0);
            assert!(near, "{text} is {wanted}, not {low}");
            if let Some(form) = crate::show::exact(&n) {
                let form = plain(&form);
                let (a, b) = x::interval(&number(&form).unwrap(), 40).unwrap();
                assert!(a <= high && low <= b, "{text} isn't {form}");
            }
            assert_eq!(from_text(&to_text(&n)), Some(n), "{text}");
        }
    });
}

/// More precise intervals are inside the less precise ones
#[test]
fn intervals_agree() {
    type Work = fn(&interval::Interval, u32) -> interval::Interval;
    let functions: [(&str, Work); 7] = [
        ("sin", interval::sin),
        ("cos", interval::cos),
        ("atan", interval::atan),
        ("asin", |a, p| {
            let near = interval::atan(a, p + 5);
            interval::asin(&(near.0 / 2, near.1 / 2), p)
        }),
        ("exp", |a, p| interval::exp(&interval::atan(a, p + 5), p).unwrap()),
        ("ln", |a, p| {
            let size = (a.0.clone().abs() + 1, a.1.clone().abs() + 1);
            interval::ln(&size, p).unwrap()
        }),
        ("ln n!", |a, p| {
            let size = (a.0.clone().abs() + 2, a.1.clone().abs() + 2);
            interval::ln_factorial(&size, p).unwrap()
        }),
    ];
    interval::init();
    let mut dice = Dice(5);
    for _ in 0..300 {
        let top = Integer::from(dice.below(1 << 40)) - (1u64 << 39);
        let bottom = Integer::from(1) << dice.below(80) as u32;
        let v = interval::from_rational(&Rational::from((top, bottom)), 60);
        for (name, f) in functions {
            let (wide, narrow) = (f(&v, 30), f(&v, 80));
            let inside = wide.0 <= narrow.0 && narrow.0 <= narrow.1 && narrow.1 <= wide.1;
            assert!(inside, "{name} of {}", v.0);
        }
    }
}

#[test]
fn doubles_are_rounded_like_the_processor() {
    calculating(|| {
        let mut dice = Dice(11);
        for _ in 0..3000 {
            let (a, b) = (dice.below(1 << 53), 1 + dice.below(1 << 53));
            let n = number(&format!("double({a}/{b})")).unwrap().rat().unwrap();
            assert_eq!(n, Rational::from_f64(a as f64 / b as f64).unwrap(), "{a}/{b}");
            let n = number(&format!("float32({a}/2^{})", b % 60)).unwrap().rat().unwrap();
            let f = (a as f64 / 2f64.powi((b % 60) as i32)) as f32;
            assert_eq!(n, Rational::from_f32(f).unwrap(), "{a} {b}");
        }
        for text in ["5e-324", "2e-324", "3e-324", "2.2250738585072014e-308", "1e-310", "1e308"] {
            let n = number(&format!("double({text})")).unwrap().rat().unwrap();
            assert_eq!(n, Rational::from_f64(text.parse().unwrap()).unwrap(), "{text}");
        }
        assert!(number("double(1.7976931348623159e308)").is_err());
    });
}

#[test]
fn names_keep_their_values() {
    calculating(|| {
        let mut ctx = Context::default();
        let (_, value) = evaluate("n = 9^9^9^9", &mut ctx).unwrap();
        let Value::Num(n) = value else { panic!("not a number") };
        ctx.variables.insert("n".into(), from_text(&to_text(&n)).unwrap());
        let last = evaluate("n mod 1000", &mut ctx).unwrap().1.number().unwrap();
        assert_eq!(last.int(), Some(Integer::from(289)));
        assert_eq!(Integer::from(-7).rem_euc(3), 2);
    });
}
