#!/usr/bin/env python3
"""Reference values for the engine's scalar functions, from mpmath at 60 digits.

    python3 -m venv .venv && .venv/bin/pip install mpmath
    .venv/bin/python scripts/tools/oracle.py > crates/core/tests/data/oracle.tsv

Each row is `expression<TAB>x<TAB>y<TAB>expected`, where the inputs are exact doubles and
`expected` is the true value rounded once to the nearest double (so the reference carries no
error of its own), or one of `inf`, `-inf`, `undefined` (not a real number). `crates/core/tests/oracle.rs`
compares the engine against these rows and keeps a ratchet of the ones it is known to miss.
The inputs favour trouble: zero, subnormals, the edges of each domain, huge arguments (sin(1e22)),
and values just either side of every jump and overflow point.
"""
import struct
import sys

import mpmath
from mpmath import mp, mpf

mp.dps = 60

def double(x):
    """The nearest double to an mpf, as a Python float (inf past the range)."""
    try:
        return float(x)
    except OverflowError:
        return float("inf") if x > 0 else float("-inf")

def key(value):
    """`repr` of a double, the shortest text that reads back as the same double."""
    if value != value:
        return "undefined"
    if value in (float("inf"), float("-inf")):
        return "inf" if value > 0 else "-inf"
    return repr(value)

def real(value):
    """A real mpf, or None when the result is complex, infinite in a way a double can't hold, or NaN."""
    if isinstance(value, mpmath.mpc):
        # Real only if the imaginary part is exactly zero: a tiny one is still a complex number.
        return value.real if value.imag == 0 else None
    return value

def pole(fn, *args):
    try:
        return real(fn(*args))
    except (ValueError, ZeroDivisionError, OverflowError):
        return None

NEXT = lambda x: struct.unpack("<d", struct.pack("<q", struct.unpack("<q", struct.pack("<d", x))[0] + 1))[0]
SPECIAL = [0.0, 5e-324, 1e-300, 1e-100, 1e-10, 1e-5, 0.1, 0.25, 0.5, 0.75, 0.9999999999999999, 1.0, 1.0000000000000002,
           1.5, 2.0, 2.5, 3.0, 3.1415926535897931, 4.0, 5.0, 7.5, 10.0, 20.0, 50.0, 100.0, 170.0, 171.0, 300.0, 700.0,
           709.0, 709.782712893384, 709.7827128933841, 710.0, 745.0, 746.0, 1e5, 1e10, 1e15, 1e22, 1e100, 1e300]
XS = sorted({v for s in SPECIAL for v in (s, -s)} | {1.5707963267948966, -1.5707963267948966, 0.7853981633974483})

UNARY = {
    "sin(x)": mpmath.sin, "cos(x)": mpmath.cos, "tan(x)": mpmath.tan,
    "asin(x)": mpmath.asin, "acos(x)": mpmath.acos, "atan(x)": mpmath.atan,
    "sinh(x)": mpmath.sinh, "cosh(x)": mpmath.cosh, "tanh(x)": mpmath.tanh,
    "asinh(x)": mpmath.asinh, "acosh(x)": mpmath.acosh, "atanh(x)": mpmath.atanh,
    "exp(x)": mpmath.exp, "ln(x)": mpmath.log, "log10(x)": mpmath.log10, "log2(x)": lambda x: mpmath.log(x, 2),
    "sqrt(x)": mpmath.sqrt, "cbrt(x)": lambda x: mpmath.cbrt(x) if x >= 0 else -mpmath.cbrt(-x),
    "gamma(x)": mpmath.gamma, "erf(x)": mpmath.erf, "erfc(x)": mpmath.erfc,
    "csc(x)": lambda x: 1 / mpmath.sin(x), "sec(x)": lambda x: 1 / mpmath.cos(x), "cot(x)": lambda x: 1 / mpmath.tan(x),
}
def real_log(x, y):
    """log base y of x as a real function: both positive, base not 1; the ends are limits."""
    if y <= 0 or y == 1 or x < 0:
        raise ValueError("not real")
    if x == 0:
        return mpmath.mpf("-inf") if y > 1 else mpmath.mpf("inf")
    return mpmath.log(x) / mpmath.log(y)

PAIRS = {"atan2(x,y)": lambda x, y: mpmath.atan2(x, y), "x^y": lambda x, y: x ** y, "log(x,y)": real_log,
         "nthroot(x,y)": None}
YS = [-3.0, -2.0, -1.0, -0.5, 0.5, 1.0, 2.0, 3.0, 10.0]

def emit(expression, x, y, expected):
    print(f"{expression}\t{x!r}\t{y!r}\t{expected}")

print(f"# mpmath {mpmath.__version__}, {mp.dps} digits; regenerate with scripts/tools/oracle.py")
for expression, fn in UNARY.items():
    for x in XS:
        if expression == "erfc(x)" and x > 28:
            emit(expression, x, 0.0, "0.0")  # erfc(28) < 1e-340: it rounds to zero, and mpmath gives up beyond this
            continue
        value = pole(fn, mpf(x))
        if value is None:
            emit(expression, x, 0.0, "undefined")
        else:
            emit(expression, x, 0.0, key(double(value)))
for expression, fn in PAIRS.items():
    if fn is None:
        continue
    for x in [v for v in XS if abs(v) < 1e6]:
        for y in YS:
            value = pole(fn, mpf(x), mpf(y))
            if value is None:
                emit(expression, x, y, "undefined")
            else:
                emit(expression, x, y, key(double(value)))
