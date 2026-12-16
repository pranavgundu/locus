//! A two-lane `f64` block interpreter, bit-identical to the scalar one in `run.rs`.
//!
//! Only operations whose IEEE-754 result is fully determined by the instruction are
//! vectorised: add, sub, mul, div, sqrt, abs, neg, floor, ceil, trunc,
//! comparisons and the logical/select family (built from masks). Everything that calls
//! libm (sin, exp, powf, ...) or has platform-specific rounding stays scalar per lane.
//! Multiply-add is never fused. NaN means "undefined"; payloads are not significant
//! because validity is decided with `is_nan`.
//!
//! The kernels are written once against the tiny [`V2`] trait. `Wasm` implements it with
//! `simd128` intrinsics (compiled only with `-C target-feature=+simd128`), `Emu` with a
//! portable `[f64; 2]` that is always compiled so the logic is tested on every target.
//!
//! Registers are `BLOCK` lanes apart and `BLOCK` is even, so an odd `n` is handled by
//! computing one extra lane inside the same register: it is in bounds, operations are
//! pure and nothing reads lanes at or beyond `n`.

#![allow(dead_code)]

use super::run::{BLOCK, NAN, Op};
use super::{Bin, Cmp, F1};

/// Two `f64` lanes. Masks are the same type: all-ones bits per true lane.
pub(super) trait V2: Copy {
    fn splat(x: f64) -> Self;
    /// # Safety
    /// `p` must be valid for reading two `f64`s (alignment not required).
    unsafe fn load(p: *const f64) -> Self;
    /// # Safety
    /// `p` must be valid for writing two `f64`s (alignment not required).
    unsafe fn store(self, p: *mut f64);
    fn add(self, o: Self) -> Self;
    fn sub(self, o: Self) -> Self;
    fn mul(self, o: Self) -> Self;
    fn div(self, o: Self) -> Self;
    fn sqrt(self) -> Self;
    fn abs(self) -> Self;
    fn neg(self) -> Self;
    fn floor(self) -> Self;
    fn ceil(self) -> Self;
    fn trunc(self) -> Self;
    fn eq(self, o: Self) -> Self;
    fn ne(self, o: Self) -> Self;
    fn lt(self, o: Self) -> Self;
    fn le(self, o: Self) -> Self;
    fn gt(self, o: Self) -> Self;
    fn ge(self, o: Self) -> Self;
    fn and(self, o: Self) -> Self;
    fn or(self, o: Self) -> Self;
    /// Lanes where `mask` is set take `a`, the others `b`.
    fn select(mask: Self, a: Self, b: Self) -> Self;
}

#[inline(always)]
fn nan_mask<V: V2>(x: V) -> V {
    x.ne(x)
}

/// A mask lane turned into 1.0 / 0.0.
#[inline(always)]
fn truth<V: V2>(m: V) -> V {
    m.and(V::splat(1.0))
}

#[inline(always)]
fn cmp_v<V: V2>(c: Cmp, x: V, y: V) -> V {
    let m = match c {
        Cmp::Eq => x.eq(y),
        Cmp::Ne => x.ne(y),
        Cmp::Lt => x.lt(y),
        Cmp::Le => x.le(y),
        Cmp::Gt => x.gt(y),
        Cmp::Ge => x.ge(y),
    };
    V::select(nan_mask(x).or(nan_mask(y)), V::splat(NAN), truth(m))
}

#[inline(always)]
fn div_v<V: V2>(x: V, y: V) -> V {
    V::select(y.eq(V::splat(0.0)), V::splat(NAN), x.div(y))
}

#[inline(always)]
fn and_v<V: V2>(a: V, b: V) -> V {
    let r = V::select(nan_mask(b), V::splat(NAN), truth(b.ne(V::splat(0.0))));
    let r = V::select(a.eq(V::splat(0.0)), V::splat(0.0), r);
    let overruled = V::select(b.eq(V::splat(0.0)), V::splat(0.0), V::splat(NAN));
    V::select(nan_mask(a), overruled, r)
}

#[inline(always)]
fn or_v<V: V2>(a: V, b: V) -> V {
    let r = V::select(nan_mask(b), V::splat(NAN), truth(b.ne(V::splat(0.0))));
    let r = V::select(a.ne(V::splat(0.0)), V::splat(1.0), r);
    let overruled = V::select(b.ne(V::splat(0.0)).and(b.eq(b)), V::splat(1.0), V::splat(NAN));
    V::select(nan_mask(a), overruled, r)
}

#[inline(always)]
fn sel_v<V: V2>(c: V, t: V, e: V) -> V {
    // An undefined condition is false, as the interpreter reads it.
    let r = V::select(c.ne(V::splat(0.0)), t, e);
    V::select(nan_mask(c), e, r)
}

#[inline(always)]
fn ptr(r: &mut [f64], reg: u32, n: usize) -> *mut f64 {
    let i = reg as usize * BLOCK;
    assert!(n <= BLOCK && i + BLOCK <= r.len());
    // SAFETY: in bounds (asserted).
    unsafe { r.as_mut_ptr().add(i) }
}

/// Base pointer of `r` after asserting every register in `regs` is in bounds.
#[inline(always)]
fn checked(r: &mut [f64], regs: &[u32], n: usize) -> *mut f64 {
    assert!(n <= BLOCK);
    for &g in regs {
        assert!(g as usize * BLOCK + BLOCK <= r.len());
    }
    r.as_mut_ptr()
}

/// `d = f(a)` over `ceil(n / 2)` pairs. `d` may equal `a` (each pair is read before it
/// is written); registers never partially overlap.
#[inline(always)]
fn un<V: V2>(r: &mut [f64], n: usize, d: u32, a: u32, f: impl Fn(V) -> V) {
    let (dp, ap) = (ptr(r, d, n), ptr(r, a, n));
    let mut l = 0;
    while l < n {
        // SAFETY: l + 1 <= n + 1 <= BLOCK for even BLOCK and l < n; asserted in `ptr`.
        unsafe { f(V::load(ap.add(l))).store(dp.add(l)) };
        l += 2;
    }
}

#[inline(always)]
fn bi<V: V2>(r: &mut [f64], n: usize, d: u32, a: u32, b: u32, f: impl Fn(V, V) -> V) {
    let (dp, ap, bp) = (ptr(r, d, n), ptr(r, a, n), ptr(r, b, n));
    let mut l = 0;
    while l < n {
        // SAFETY: as in `un`.
        unsafe { f(V::load(ap.add(l)), V::load(bp.add(l))).store(dp.add(l)) };
        l += 2;
    }
}

/// Run `code` over `n` lanes; operations without an exact vector form defer to
/// `scalar`, which receives the single operation.
#[inline(always)]
pub(super) fn run_block<V: V2>(
    code: &[Op],
    r: &mut [f64],
    n: usize,
    scalar: fn(&[Op], &mut [f64], usize),
) {
    for op in code {
        match op {
            Op::Neg { d, a } => un::<V>(r, n, *d, *a, |x| x.neg()),
            Op::Bin { d, op: bop, a, b } => match bop {
                Bin::Add => bi::<V>(r, n, *d, *a, *b, |x, y| x.add(y)),
                Bin::Sub => bi::<V>(r, n, *d, *a, *b, |x, y| x.sub(y)),
                Bin::Mul => bi::<V>(r, n, *d, *a, *b, |x, y| x.mul(y)),
                Bin::Div => bi::<V>(r, n, *d, *a, *b, div_v),
                Bin::Rem | Bin::Pow => scalar(std::slice::from_ref(op), r, n),
            },
            Op::Cmp { d, c, a, b } => {
                let c = *c;
                bi::<V>(r, n, *d, *a, *b, |x, y| cmp_v(c, x, y));
            }
            Op::And { d, a, b } => bi::<V>(r, n, *d, *a, *b, and_v),
            Op::Or { d, a, b } => bi::<V>(r, n, *d, *a, *b, or_v),
            Op::Sel { d, c, t, e } => {
                let (dp, cp, tp, ep) = (ptr(r, *d, n), ptr(r, *c, n), ptr(r, *t, n), ptr(r, *e, n));
                let mut l = 0;
                while l < n {
                    // SAFETY: as in `un`.
                    unsafe {
                        let v = sel_v(V::load(cp.add(l)), V::load(tp.add(l)), V::load(ep.add(l)));
                        v.store(dp.add(l));
                    }
                    l += 2;
                }
            }
            Op::Skip { .. } => {}
            Op::F1 { d, f, degrees: false, a } => match f {
                F1::Sqrt => un::<V>(r, n, *d, *a, |x| x.sqrt()),
                F1::Abs => un::<V>(r, n, *d, *a, |x| x.abs()),
                F1::Floor => un::<V>(r, n, *d, *a, |x| x.floor()),
                F1::Ceil => un::<V>(r, n, *d, *a, |x| x.ceil()),
                F1::Trunc => un::<V>(r, n, *d, *a, |x| x.trunc()),
                _ => scalar(std::slice::from_ref(op), r, n),
            },
            Op::IsDefined { d, a } => {
                un::<V>(r, n, *d, *a, |x| truth(x.eq(x)));
            }
            // MinMax stays scalar: which zero `f64::max(0, -0)` returns depends on the target's
            // lowering (wasm select, aarch64 fmaxnm, x86 maxsd), and the tree evaluator uses
            // that same `f64::max`, so only the scalar path is bit-identical everywhere.
            Op::Mov { d, s } => {
                let (di, si) = (*d as usize * BLOCK, *s as usize * BLOCK);
                r.copy_within(si..si + n, di);
            }
            Op::Guard { d, v, checks } => {
                let (dp, vp) = (ptr(r, *d, n), ptr(r, *v, n));
                let base = checked(r, checks, n);
                let mut l = 0;
                while l < n {
                    let mut bad = V::splat(0.0);
                    for a in checks.iter() {
                        // SAFETY: bounds checked by `checked`.
                        bad = bad.or(nan_mask(unsafe { V::load(base.add(*a as usize * BLOCK + l)) }));
                    }
                    // SAFETY: as in `un`.
                    unsafe { V::select(bad, V::splat(NAN), V::load(vp.add(l))).store(dp.add(l)) };
                    l += 2;
                }
            }
            _ => scalar(std::slice::from_ref(op), r, n),
        }
    }
}

// ---------------------------------------------------------------------------
// Backends.
// ---------------------------------------------------------------------------

/// Portable two-lane emulation, built from the same scalar operations.
#[derive(Clone, Copy)]
pub(super) struct Emu([f64; 2]);

#[allow(dead_code)]
impl Emu {
    #[inline(always)]
    fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Emu([f(self.0[0]), f(self.0[1])])
    }
    #[inline(always)]
    fn zip(self, o: Self, f: impl Fn(f64, f64) -> f64) -> Self {
        Emu([f(self.0[0], o.0[0]), f(self.0[1], o.0[1])])
    }
    #[inline(always)]
    fn test(self, o: Self, f: impl Fn(f64, f64) -> bool) -> Self {
        self.zip(o, |a, b| if f(a, b) { f64::from_bits(!0) } else { 0.0 })
    }
    pub(super) fn lanes(self) -> [f64; 2] {
        self.0
    }
}

impl V2 for Emu {
    #[inline(always)]
    fn splat(x: f64) -> Self {
        Emu([x, x])
    }
    #[inline(always)]
    unsafe fn load(p: *const f64) -> Self {
        // SAFETY: the caller guarantees two readable f64s.
        unsafe { Emu([p.read_unaligned(), p.add(1).read_unaligned()]) }
    }
    #[inline(always)]
    unsafe fn store(self, p: *mut f64) {
        // SAFETY: the caller guarantees two writable f64s.
        unsafe {
            p.write_unaligned(self.0[0]);
            p.add(1).write_unaligned(self.0[1]);
        }
    }
    fn add(self, o: Self) -> Self {
        self.zip(o, |a, b| a + b)
    }
    fn sub(self, o: Self) -> Self {
        self.zip(o, |a, b| a - b)
    }
    fn mul(self, o: Self) -> Self {
        self.zip(o, |a, b| a * b)
    }
    fn div(self, o: Self) -> Self {
        self.zip(o, |a, b| a / b)
    }
    fn sqrt(self) -> Self {
        self.map(f64::sqrt)
    }
    fn abs(self) -> Self {
        self.map(f64::abs)
    }
    fn neg(self) -> Self {
        self.map(|a| -a)
    }
    fn floor(self) -> Self {
        self.map(f64::floor)
    }
    fn ceil(self) -> Self {
        self.map(f64::ceil)
    }
    fn trunc(self) -> Self {
        self.map(f64::trunc)
    }
    fn eq(self, o: Self) -> Self {
        self.test(o, |a, b| a == b)
    }
    fn ne(self, o: Self) -> Self {
        self.test(o, |a, b| a != b)
    }
    fn lt(self, o: Self) -> Self {
        self.test(o, |a, b| a < b)
    }
    fn le(self, o: Self) -> Self {
        self.test(o, |a, b| a <= b)
    }
    fn gt(self, o: Self) -> Self {
        self.test(o, |a, b| a > b)
    }
    fn ge(self, o: Self) -> Self {
        self.test(o, |a, b| a >= b)
    }
    fn and(self, o: Self) -> Self {
        self.zip(o, |a, b| f64::from_bits(a.to_bits() & b.to_bits()))
    }
    fn or(self, o: Self) -> Self {
        self.zip(o, |a, b| f64::from_bits(a.to_bits() | b.to_bits()))
    }
    fn select(mask: Self, a: Self, b: Self) -> Self {
        let pick = |m: f64, x: f64, y: f64| {
            f64::from_bits((x.to_bits() & m.to_bits()) | (y.to_bits() & !m.to_bits()))
        };
        Emu([
            pick(mask.0[0], a.0[0], b.0[0]),
            pick(mask.0[1], a.0[1], b.0[1]),
        ])
    }
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub(super) use wasm::Wasm;

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod wasm {
    use super::V2;
    use core::arch::wasm32::*;

    #[derive(Clone, Copy)]
    pub(in super::super) struct Wasm(v128);

    impl V2 for Wasm {
        #[inline(always)]
        fn splat(x: f64) -> Self {
            Wasm(f64x2_splat(x))
        }
        #[inline(always)]
        unsafe fn load(p: *const f64) -> Self {
            // SAFETY: v128_load permits any alignment; the caller guarantees bounds.
            Wasm(unsafe { v128_load(p.cast()) })
        }
        #[inline(always)]
        unsafe fn store(self, p: *mut f64) {
            // SAFETY: as in `load`.
            unsafe { v128_store(p.cast(), self.0) }
        }
        #[inline(always)]
        fn add(self, o: Self) -> Self {
            Wasm(f64x2_add(self.0, o.0))
        }
        #[inline(always)]
        fn sub(self, o: Self) -> Self {
            Wasm(f64x2_sub(self.0, o.0))
        }
        #[inline(always)]
        fn mul(self, o: Self) -> Self {
            Wasm(f64x2_mul(self.0, o.0))
        }
        #[inline(always)]
        fn div(self, o: Self) -> Self {
            Wasm(f64x2_div(self.0, o.0))
        }
        #[inline(always)]
        fn sqrt(self) -> Self {
            Wasm(f64x2_sqrt(self.0))
        }
        #[inline(always)]
        fn abs(self) -> Self {
            Wasm(f64x2_abs(self.0))
        }
        #[inline(always)]
        fn neg(self) -> Self {
            Wasm(f64x2_neg(self.0))
        }
        #[inline(always)]
        fn floor(self) -> Self {
            Wasm(f64x2_floor(self.0))
        }
        #[inline(always)]
        fn ceil(self) -> Self {
            Wasm(f64x2_ceil(self.0))
        }
        #[inline(always)]
        fn trunc(self) -> Self {
            Wasm(f64x2_trunc(self.0))
        }
        #[inline(always)]
        fn eq(self, o: Self) -> Self {
            Wasm(f64x2_eq(self.0, o.0))
        }
        #[inline(always)]
        fn ne(self, o: Self) -> Self {
            Wasm(f64x2_ne(self.0, o.0))
        }
        #[inline(always)]
        fn lt(self, o: Self) -> Self {
            Wasm(f64x2_lt(self.0, o.0))
        }
        #[inline(always)]
        fn le(self, o: Self) -> Self {
            Wasm(f64x2_le(self.0, o.0))
        }
        #[inline(always)]
        fn gt(self, o: Self) -> Self {
            Wasm(f64x2_gt(self.0, o.0))
        }
        #[inline(always)]
        fn ge(self, o: Self) -> Self {
            Wasm(f64x2_ge(self.0, o.0))
        }
        #[inline(always)]
        fn and(self, o: Self) -> Self {
            Wasm(v128_and(self.0, o.0))
        }
        #[inline(always)]
        fn or(self, o: Self) -> Self {
            Wasm(v128_or(self.0, o.0))
        }
        #[inline(always)]
        fn select(mask: Self, a: Self, b: Self) -> Self {
            Wasm(v128_bitselect(a.0, b.0, mask.0))
        }
    }
}
