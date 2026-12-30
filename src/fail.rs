// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Why there is no result.

pub type R<T> = Result<T, Fail>;

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// There is no answer: the text says why, and where in the formula
    Calc(String, Option<usize>),
    /// Two numbers are the same for as many digits as were tried
    Undecided,
    /// The number is too large even for scientific notation
    Huge,
    /// The interval is too wide for this: more digits may help
    Vague,
    /// Not a whole number, or not known to be one
    NotWhole,
    /// The exact form is too long to be read
    TooLong,
}

impl Fail {
    /// Whether it's an answer to the user, rather than for the calculator
    pub fn is_final(&self) -> bool {
        matches!(self, Fail::Calc(..) | Fail::Undecided)
    }

    pub fn place(&self) -> Option<usize> {
        if let Fail::Calc(_, place) = self { *place } else { None }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Fail::Calc(text, _) => text,
            Fail::Undecided | Fail::Vague => "This is too hard to work out",
            Fail::Huge => "This is too large to work out",
            Fail::NotWhole => "This is for whole numbers",
            Fail::TooLong => "This is too long to show",
        })
    }
}

/// Fails with a reason for the user
pub fn fail<T>(text: impl Into<String>) -> R<T> {
    Err(Fail::Calc(text.into(), None))
}
