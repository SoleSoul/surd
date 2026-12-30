# Agent instructions

Surd is a calculator that keeps numbers exact and says so when it can't. It is
one small program in Rust with GTK 4, for light desktops and old computers.

## The code

| | |
|---|---|
| `src/parse.rs` | text to a tree |
| `src/evaluate.rs` | the functions; `FUNCTIONS` is also the window's reference |
| `src/exact.rs` | the numbers: sums of fractions times powers of 2, π, ln 3… |
| `src/interval.rs` | their digits, by interval arithmetic with MPFR |
| `src/factor.rs` | primes |
| `src/show.rs` | values to text |
| `src/worker.rs`, `src/engine.rs` | the process that calculates, and the window's side of it |
| `src/window.rs`, `src/style.css` | the window |
| `src/main.rs` | the command line |

The window runs its own executable with `--worker` to calculate, and kills it
when it takes too long. GMP aborts when it has no memory, which ends only that
process.

## Rules

- A result is never wrong in silence. What comes after `=` is the value, and
  what comes after `≈` has only right digits. Failing with a reason is better
  than guessing.
- Nothing takes long: size limits in `exact.rs` keep calculations short.
- The examples in `README.md` and `docs/PROOF.md` are run by
  `tests/pages.rs`. Put in only what the program printed.
- Keep it light. Weigh each dependency, and look at the size, start time and
  memory after changes to the window. The window is drawn with GTK's cairo
  renderer for that reason (`GSK_RENDERER`): with a graphics card it took 10
  times the memory and time to start. Nothing may be animated while the window
  is idle; even a blinking cursor took 30% of a processor's core.
- Look at the window in a compositor that draws with the graphics card (for a
  headless wlroots one, `WLR_RENDERER=gles2`). Only there does GTK redraw just
  the changed part of the window, and leave rows of pixels out; with pixman
  it always draws all of it. `GSK_DEBUG=full-redraw` shows how it should look.
- Use only what GTK 4.6 has.

## Checks

    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test

A change to the window has to be looked at in the window too, in a light and a
dark theme.

## Handoff between sessions

`HANDOFF.md` at the top (local, excluded from git in `.git/info/exclude`)
says where the last session left off, whichever agent ran it. It holds
only transient work left to be done that doesn't belong in the tracked
docs, and is empty otherwise. Read it before starting. Before finishing
(a task done, or work left uncommitted), rewrite it with what is left:

- the git state: unpushed commits, and each uncommitted change with what
  it is, which request it came from and whether the user approved it;
- open threads: unfinished work, questions waiting for the user, things
  left untested.

Keep it the current state, not a log: drop what is done, and leave the
file empty when nothing is left. Durable context goes in the tracked
docs, not here. If the working tree has changes it doesn't explain, find
out whose they are (ask the user, or search your earlier sessions)
before committing or reverting them.

## Releases

Set the version in `Cargo.toml` and run `cargo build` so that `Cargo.lock`
follows, add it to `CHANGELOG.md`, commit, tag `vX.Y.Z` and push the tag. The
AUR package builds from the tag.
