# Surd

**A calculator that gets it right.** Small, fast and exact, for the Linux
desktop and the command line.

<p align="center">
  <picture>
    <source media="(min-resolution: 1.25dppx)" srcset="docs/images/surd@2x.png">
    <img src="docs/images/surd.png" width="560" alt="Surd's window. Its display says that 0.1 + 0.2 = 0.3 is true, gives the last ten digits of 9^9^9^9 and the first fifty of a billion factorial, and shows that e^(π√163) is 262537412640768743.99999999999925…, which a double makes 262537412640768736">
  </picture>
</p>

Most calculators work with rounded numbers, so 0.1 + 0.2 isn't quite 0.3, and
large numbers end in "overflow" or a frozen window. Surd keeps the number
itself, and rounds only what it shows you.

```console
$ surd '0.1 + 0.2 = 0.3'
True
$ surd '√8 + 1/3'
= (6√2 + 1)/3
≈ 3.1617604580795234309
$ surd '9^9^9^9 mod 10^10'
= 1045865289
$ surd '(10^9)!'
= 1000000000!
≈ 9.9046265792229937373×10^8565705522
$ surd '10^30 + 1 - 10^30'
= 1
$ surd 'tan(π/2)'
surd: Undefined: the tangent of a right angle
```

The [proof page](docs/PROOF.md) has many more, and each of them is a test, so
it can't promise what the program doesn't do.

## Why Surd

- **Exact.** Fractions, roots, π, e and logarithms stay what they are: √2 · √8
  is 4, `log2(8^100)` is 300, sin 30° is 0.5.
- **Digits you can trust.** After `=` is the value itself. After `≈` are its
  first digits, right but for the rounding of the last, up to 500 of them in
  the window.
- **No number is too large.** 9^9^9^9 has more digits than the universe has
  atoms. Surd tells you its size and its last digits, and calculates on.
- **It never freezes.** Results appear while you type. What takes too long is
  stopped, and the window stays usable meanwhile.
- **It's honest.** It says when something is undefined, too hard, or checked
  but not proven.
- **It shows how it read your formula**, so a forgotten parenthesis is easy to
  see.
- **Made for computer science too.** Hex, binary, octal, two's complement,
  bitwise operations, modular powers and inverses, primes and factors, C(n, k),
  sums, and exactly what a `double` or a `float` makes of a number.
- **Light.** One file of 1.9 MB. On the author's desktop its window opens in
  about 0.1 seconds and takes 14 MB of memory of its own. It needs no graphics
  acceleration, so it suits small desktops and old laptops.

## Install

On Arch Linux, from the [AUR](https://aur.archlinux.org/packages/surd), for
example:

    yay -S surd

Elsewhere, build it. This takes Rust 1.88 or later, GTK 4.6 or later with its
development files, a C compiler, make and m4:

    make
    sudo make install

If your fingers type `calc`, `sudo make install ALIAS=calc` adds that name.

The first build also builds GMP and MPFR, the libraries of large numbers, into
the program. To use the system's instead, build with
`cargo build --release --features system-libs`.

## Use

**Surd Calculator** is in your applications menu, or run `surd`. Type a
formula, or press the keys:

| | |
|---|---|
| `2^100`, `5!`, `√2`, `17 mod 5`, `2π`, `30°`, `5%` | as you'd write them |
| `0xFF`, `0b101`, `1 << 8`, `a & b`, `~a` | bits |
| `e^π > π^e` | comparing |
| `x = 5`, then `x^2` | names |
| `ans` | the last result; a formula that starts with `+` goes on from it |
| Up, Down, Esc | earlier formulas, clear |
| Ctrl+N, Ctrl+Q | another window, close them all |

The **Reference** button lists all the functions.

With a formula, `surd` prints the result and opens no window:

```console
$ surd -d 50 '√2'
≈ 1.4142135623730950488016887242096980785696718753769
$ surd --degrees 'sin(30)'
= 0.5
$ surd 'x = 12!' 'factor(x)'
= 479001600
= 2^10 · 3^5 · 5^2 · 7 · 11
```

It works with real numbers only. There are no complex numbers, equations,
plots or units.

## The name

A surd is a root that can't be written as a fraction, like √2. Other
calculators round it. This one keeps it.

## License

GPL-3.0-or-later. Surd stands on [GMP](https://gmplib.org),
[MPFR](https://www.mpfr.org) and [GTK](https://gtk.org).
