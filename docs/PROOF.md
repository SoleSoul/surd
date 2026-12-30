# Proof of ability

Every example on this page is a test. `cargo test` runs each command below
with the real program and fails if a single character of the output differs, or
if a command takes longer than 5 seconds. So nothing here is a mock-up, and you
can paste any line into a terminal, or the formula into the window.

`=` comes before the value itself. `≈` comes before its first digits, which are
right but for the rounding of the last.

## What floating point gets wrong

Most calculators and programming languages calculate with 64-bit floating
point numbers ("doubles"). These are the same formulas in Python's, and in
Surd:

| Formula | Doubles | Surd |
|---|---|---|
| 0.1 + 0.2 = 0.3 | False | True |
| 10^30 + 1 − 10^30 | 0 | 1 |
| √2 · √8 | 4.000000000000001 | 4 |
| sin(π) | 1.2246467991473532e-16 | 0 |
| tan(π/2) | 1.633123935319537e+16 | Undefined |
| (1 + 1/10^20)^(10^20) | 1.0 | 2.7182818284590452353 |
| √(10^40 + 1) − 10^20 | 0 | 5×10^(-21) |
| 9^9^9 mod 10 | Numerical result out of range | 9 |

```console
$ surd '0.1 + 0.2 = 0.3'
True
$ surd '10^30 + 1 - 10^30'
= 1
$ surd '√2 * √8'
= 4
$ surd 'sin(π)'
= 0
$ surd 'tan(π/2)'
surd: Undefined: the tangent of a right angle
$ surd '(1 + 1/10^20)^(10^20)'
= 100000000000000000001^100000000000000000000/10^2000000000000000000000
≈ 2.7182818284590452353
$ surd '√(10^40 + 1) - 10^20'
≈ 5×10^(-21)
$ surd '9^9^9 mod 10'
= 9
```

And when what you want to know is what a double does, it tells you exactly:

```console
$ surd -d 60 'double(0.1)'
= 3602879701896397/36028797018963968
≈ 0.1000000000000000055511151231257827021181583404541015625
$ surd 'double(0.1) + double(0.2) = double(0.3)'
False
$ surd 'float32(16777217)'
= 16777216
```

## Exact forms

```console
$ surd '1/3 + 1/7'
= 10/21
= 0.(476190)
$ surd '√8 + 1/3'
= (6√2 + 1)/3
≈ 3.1617604580795234309
$ surd '1/(√2 - 1)'
= √2 + 1
≈ 2.4142135623730950488
$ surd 'cos(π/12)'
= (√2 + √6)/4
≈ 0.96592582628906828675
$ surd 'log2(8^100)'
= 300
$ surd 'e^(ln 5 + ln 7)'
= 35
$ surd 'sinh(1)^2 - cosh(1)^2'
= -1
$ surd 'sum(k, 0, ∞, 1/2^k)'
= 2
```

## Numbers that don't fit in the universe

9^9^9^9 has about 10^369693099 digits, far more than there are atoms to write
them on. Its last ten are no trouble:

```console
$ surd '9^9^9^9'
= 3^(2·3^774840978)
≈ 10^(4.08534857908×10^369693099)
$ surd '9^9^9^9 mod 10^10'
= 1045865289
```

The factorial of a billion has 8,565,705,523 digits. These are the first ones:

```console
$ surd '(10^9)!'
= 1000000000!
≈ 9.9046265792229937373×10^8565705522
```

Such numbers can be compared, divided and chosen from:

```console
$ surd '9^9^9^9 > (10^100)!'
True
$ surd '2^2^100 > 3^3^60'
True
$ surd '(10^100)! / (10^100 - 1)!'
= 10^100
$ surd 'C(10^1200, 100)'
≈ 1.0715102881254669232×10^119842
$ surd 'floor(log2(10^10^10))'
= 33219280948
```

## Digits that are right

This looks like a whole number on most calculators. It isn't one:

```console
$ surd -d 40 'e^(π√163)'
= e^(√163·π)
≈ 262537412640768743.9999999999992500725972
$ surd 'e^(π√163) = 262537412640768744'
False
$ surd -d 50 'e^(π√163) - 262537412640768744'
= e^(√163·π) - 262537412640768744
≈ -7.4992740280181431112064614366266300913729246258962×10^(-13)
```

355/226 is so close to π/2 that doubles get only 9 digits of its tangent right
(-7497258.179…), and 2^1000 radians are about 10^300 turns around the circle:

```console
$ surd 'tan(355/226)'
= sin(355/226)/cos(355/226)
≈ -7497258.1853255871129
$ surd 'sin(2^1000)'
≈ -0.15920170308624243824
```

A hundred digits of π:

```console
$ surd -d 100 'π'
≈ 3.141592653589793238462643383279502884197169399375105820974944592307816406286208998628034825342117068
```

## Whole numbers

```console
$ surd '2^200'
= 1606938044258990275541962092341162602522202993782792835301376
$ surd 'factor(2^64 + 1)'
= 274177 · 67280421310721
$ surd 'factor(50!)'
= 2^47 · 3^22 · 5^12 · 7^8 · 11^4 · 13^3 · 17^2 · 19^2 · 23^2 · 29 · 31 · 37 · 41 · 43 · 47
$ surd 'nextprime(10^50)'
= 100000000000000000000000000000000000000000000000151
$ surd '2^1000 mod 1000000007'
= 688423210
$ surd 'modinv(3, 11)'
= 4
$ surd 'C(52, 5)'
= 2598960
$ surd 'gcd(fib(120), fib(80)) = fib(40)'
True
$ surd 'int(0xFFFFFFFF, 32)'
= -1
```

## Knowing what it doesn't know

A calculator you can trust also has to say when it can't, or isn't sure:

```console
$ surd '1/0'
surd: Undefined: division by zero
$ surd '√(3 + 2√2) = 1 + √2'
True
surd: They are equal to 1000 digits. That isn't a proof
$ surd 'isprime(2^521 - 1)'
True
surd: Prime by 40 Miller-Rabin tests, which isn't a proof, but they are wrong less than once in 10²⁴ times
$ surd '0^0'
= 1
surd: 0⁰ is taken as 1, as in combinatorics; as a limit it has no value
$ surd 'sum(k, 1, ∞, 1/k^2)'
surd: Of the infinite sums, only geometric ones (r^k) are worked out
$ surd 'e^(iπ)'
surd: Complex numbers aren't supported
```

## How it does this

- A value is kept as a sum of fractions times powers of 2, √3, π, e, ln 5 and
  so on, never as a rounded number. That is why √2 · √8 is 4 and not nearly 4.
- Powers and factorials that are too large to write out stay as they are.
  Remainders of them come from Euler's theorem, and their size from their
  logarithms.
- Digits come from interval arithmetic. Each step rounds down for the lower end
  and up for the upper end, so the value is surely between them. If both ends
  don't agree on the digits shown, it starts over with more precision.
- Each calculation runs in a process of its own, which is stopped if it takes
  too long. The window never freezes.

## How it is tested

Besides this page, `cargo test`:

- does random arithmetic with fractions, and compares the results with exact
  fractions worked out separately;
- compares 100 digits of π with the published ones;
- checks of random formulas that the simplified form and the original agree in
  their digits, and that intervals of low precision contain those of high
  precision;
- compares rounding to doubles with what the processor does;
- runs formulas made to be too hard, and checks that each ends soon.

Before the first release, about 160,000 random formulas were also run through
Surd and through an earlier version of this calculator in Python. The
differences that were left were in how a result is written, or formulas that
only the Python version gave up on. Both have the same author and the same
design, so this finds slips, not mistakes in the design.

## What it doesn't do

Complex numbers, matrices, equations, integrals, plots and units.
