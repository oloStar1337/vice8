//! Use the host's two native conversions only after checking their rounding,
//! subnormals, infinities, and NaN bits on the active device.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::bitcode::{Attr, Bin, Cast, Term, V, pred};
use super::shader::{Shader, flags};

static NATIVE: AtomicBool = AtomicBool::new(false);
static NATIVE_RTZ: AtomicBool = AtomicBool::new(false);
static NATIVE_OPS: AtomicBool = AtomicBool::new(false);
static NATIVE_MIN_MAX: AtomicBool = AtomicBool::new(false);

/// Select native instructions after the device probe. Part of the shader cache key.
pub fn set_native(on: bool) {
    NATIVE.store(on, Relaxed);
    NATIVE_RTZ.store(on, Relaxed);
}

pub fn native() -> bool {
    NATIVE.load(Relaxed)
}

/// Independent acceptance of the mixed path. Reset by set_native when
/// selecting a new device or a manifest profile.
pub fn set_native_rtz(on: bool) {
    NATIVE_RTZ.store(on, Relaxed);
}

pub fn native_rtz() -> bool {
    NATIVE_RTZ.load(Relaxed)
}

pub(super) fn verified_conversion(rtz: bool) -> bool {
    if rtz { native_rtz() } else { native() }
}

/// Hardware native 16-bit shader ops (`Native16BitShaderOpsSupported` on AMD):
/// enables half ALU independently of conversion accuracy. Overrideable via `VICE8_NATIVE_HALF_OPS=0|1`.
pub fn set_native_ops(on: bool) {
    NATIVE_OPS.store(on, Relaxed);
}

pub fn native_ops() -> bool {
    match std::env::var("VICE8_NATIVE_HALF_OPS").ok().as_deref().map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => NATIVE_OPS.load(Relaxed),
    }
}

/// Whether the active GPU/driver preserves `-0 < +0` through raw DXIL `FMin`/`FMax`
/// (verified by [`min_max_probe`] at device startup). Part of the shader cache key.
pub fn set_native_min_max(on: bool) {
    NATIVE_MIN_MAX.store(on, Relaxed);
}

pub fn native_min_max() -> bool {
    NATIVE_MIN_MAX.load(Relaxed)
}
impl Shader {
    /// Match the integer emulation with operations D3D fixes
    /// exactly (integers, bit casts, `Round_ne`/`Round_z` to an integer, `fptoui` of an
    /// integer under 2^11): the normal halves as there; below the smallest normal half
    /// `fptoui(round(|x| * 2^24))`, the product made exactly by adding 24 to the exponent
    /// field; the NaN as there. `exact` (the f32 is a half, an infinity or a NaN): no
    /// rounding.
    pub(super) fn narrow_exact(&mut self, c: usize, f: V, rtz: bool, exact: bool) -> V {
        let x = self.m.cast(c, Cast::Bitcast, f, self.t.i32);
        let k = |l: &mut Self, v: u32| l.m.i32(v);
        let (k13, k16) = (k(self, 13), k(self, 16));
        let t = self.m.bin(c, Bin::LShr, x, k16);
        let m = k(self, 0x8000);
        let sign = self.m.bin(c, Bin::And, t, m);
        let m = k(self, 0x7FFF_FFFF);
        let a = self.m.bin(c, Bin::And, x, m);
        // Normal halves: the exponent rebased, the mantissa rounded (not for exact ones).
        let bias = k(self, 0x3800_0000);
        let rebased = self.m.bin(c, Bin::Sub, a, bias);
        let normal = if exact || rtz {
            self.m.bin(c, Bin::LShr, rebased, k13)
        } else {
            let one = k(self, 1);
            let lsb = self.m.bin(c, Bin::LShr, rebased, k13);
            let lsb = self.m.bin(c, Bin::And, lsb, one);
            let half = k(self, 0xFFF);
            let up = self.m.bin(c, Bin::Add, rebased, half);
            let up = self.m.bin(c, Bin::Add, up, lsb);
            self.m.bin(c, Bin::LShr, up, k13)
        };
        let inf = k(self, 0x7C00);
        let over = self.m.cmp(c, pred::IUGE, normal, inf);
        let infinity = k(self, 0x7F80_0000);
        let normal = if rtz && !exact {
            // An overflow is the largest half toward zero; an infinity stays one.
            let big = k(self, 0x7BFF);
            let normal = self.m.select(c, over, big, normal);
            let is_inf = self.m.cmp(c, pred::EQ, a, infinity);
            self.m.select(c, is_inf, inf, normal)
        } else {
            // (to nearest an infinity is past the largest half too)
            self.m.select(c, over, inf, normal)
        };
        // Below the smallest normal half: |x| * 2^24 (exact: the exponent field moved up by
        // 24), rounded to an integer, is the half's bits; an f32 denormal gives 0.
        let scale = k(self, 0x0C00_0000);
        let scaled = self.m.bin(c, Bin::Add, a, scale);
        let scaled = self.m.cast(c, Cast::Bitcast, scaled, self.t.f32);
        let scaled = if exact {
            scaled
        } else {
            self.op(c, "unary.f32", Attr::ReadNone, self.t.f32, if rtz { 29 } else { 26 }, &[scaled])
        };
        let den = self.m.cast(c, Cast::FpToUi, scaled, self.t.i32);
        let min_normal = k(self, 0x3880_0000);
        let small = self.m.cmp(c, pred::IULT, a, min_normal);
        let r = self.m.select(c, small, den, normal);
        // NaN: the top of its payload, quieted (as the emulation, as RDNA2 converts).
        let is_nan = self.m.cmp(c, pred::IUGT, a, infinity);
        let payload = self.m.bin(c, Bin::LShr, a, k13);
        let (low10, quiet) = (k(self, 0x3FF), k(self, 0x7E00));
        let payload = self.m.bin(c, Bin::And, payload, low10);
        let nan = self.m.bin(c, Bin::Or, payload, quiet);
        let r = self.m.select(c, is_nan, nan, r);
        self.m.bin(c, Bin::Or, r, sign)
    }

    pub(super) fn narrow_native(&mut self, block: usize, f: V, toward_zero: bool) -> V {
        if toward_zero {
            return self.op(
                block,
                "legacyF32ToF16",
                Attr::ReadNone,
                self.t.i32,
                130,
                &[f],
            );
        }
        self.flags |= flags::NATIVE_LOW_PRECISION;
        let half = self.m.half();
        let word = self.m.int(16);
        // A narrow followed by a widen must round even if its bits never leave
        // the shader. On RADV a bare fptrunc + legacyF16ToF32 can disappear
        // between a reciprocal and a multiply. Convert the magnitude and carry
        // the guest sign separately. This preserves signed zero and NaN bits.
        let raw = self.m.cast(block, Cast::Bitcast, f, self.t.i32);
        let magnitude_mask = self.m.i32(0x7fff_ffff);
        let magnitude = self.m.bin(block, Bin::And, raw, magnitude_mask);
        let positive = self.m.cast(block, Cast::Bitcast, magnitude, self.t.f32);
        let rounded = self.m.cast(block, Cast::FpTrunc, positive, half);
        let bits = self.m.cast(block, Cast::Bitcast, rounded, word);
        let bits = self.m.cast(block, Cast::ZExt, bits, self.t.i32);
        let shift = self.m.i32(16);
        let sign = self.m.bin(block, Bin::LShr, raw, shift);
        let sign_mask = self.m.i32(0x8000);
        let sign = self.m.bin(block, Bin::And, sign, sign_mask);
        self.m.bin(block, Bin::Or, bits, sign)
    }
}

// Input bits, nearest even, and toward zero. Probe both signs of each.
const CASES: &[(u32, u16, u16)] = &[
    (0x00000000, 0x0000, 0x0000),
    (0x00000001, 0x0000, 0x0000),
    (0x007fffff, 0x0000, 0x0000),
    (0x00800000, 0x0000, 0x0000),
    (0x32ffffff, 0x0000, 0x0000),
    (0x33000000, 0x0000, 0x0000),
    (0x33000001, 0x0001, 0x0000),
    (0x337fffff, 0x0001, 0x0000),
    (0x33800000, 0x0001, 0x0001),
    (0x33c00000, 0x0002, 0x0001),
    (0x33c00001, 0x0002, 0x0001),
    (0x387fbfff, 0x03ff, 0x03fe),
    (0x387fc000, 0x03ff, 0x03ff),
    (0x387fdfff, 0x03ff, 0x03ff),
    (0x387fe000, 0x0400, 0x03ff),
    (0x387fffff, 0x0400, 0x03ff),
    (0x38800000, 0x0400, 0x0400),
    (0x38801000, 0x0400, 0x0400),
    (0x3f800fff, 0x3c00, 0x3c00),
    (0x3f801000, 0x3c00, 0x3c00),
    (0x3f801001, 0x3c01, 0x3c00),
    (0x3f802000, 0x3c01, 0x3c01),
    (0x3f803000, 0x3c02, 0x3c01),
    (0x477fdfff, 0x7bff, 0x7bfe),
    (0x477fe000, 0x7bff, 0x7bff),
    (0x477fefff, 0x7bff, 0x7bff),
    (0x477ff000, 0x7c00, 0x7bff),
    (0x477fffff, 0x7c00, 0x7bff),
    (0x47800000, 0x7c00, 0x7bff),
    (0x7f7fffff, 0x7c00, 0x7bff),
    (0x7f800000, 0x7c00, 0x7c00),
    (0x7f800001, 0x7e00, 0x7e00),
    (0x7f802001, 0x7e01, 0x7e01),
    (0x7fa02001, 0x7f01, 0x7f01),
    (0x7fc00000, 0x7e00, 0x7e00),
    (0x7fc02000, 0x7e01, 0x7e01),
    (0x7fffffff, 0x7fff, 0x7fff),
];

// x, then the packed results of half(x * half(1 / x)) for both modes.
// These cases expose a lost intermediate rounding, including finite overflow.
const ROUND_TRIPS: &[(u32, u32)] = &[
    (0x767c, 0x3c01_3bfd),
    (0x8de0, 0x3bff_3bff),
    (0x0001, 0x7c00_1bff),
    (0x7bff, 0x3bff_3bff),
    (0xfbff, 0x3bff_3bff),
    (0x3555, 0x3c00_3bff),
    (0xb555, 0x3c00_3bff),
    (0x3c00, 0x3c00_3c00),
];

/// Make one compute invocation per input. The output root UAV is u0, space 1.
/// The probe and the translated programs use the same conversion instructions.
pub fn probe() -> (Vec<u8>, Vec<[u32; 2]>) {
    conversion_probe(true, true)
}

/// Exercise the shared exact lowering on the same inputs as the hardware probe.
pub fn exact_probe() -> (Vec<u8>, Vec<[u32; 2]>) {
    conversion_probe(false, false)
}

/// The combination used when only the RTZ instruction passes the probe.
pub fn mixed_probe() -> (Vec<u8>, Vec<[u32; 2]>) {
    conversion_probe(false, true)
}

fn conversion_probe(native_nearest: bool, native_zero: bool) -> (Vec<u8>, Vec<[u32; 2]>) {
    let mut shader = Shader::new(false);
    shader.threads = Some([1, 1, 1]);
    let c = shader.entry;
    let mut inputs = Vec::new();
    let mut expected = Vec::new();
    let mut round_trips = Vec::new();
    for &(bits, nearest, trunc) in CASES {
        for sign in [0u32, 0x8000_0000] {
            inputs.push(shader.m.i32(bits | sign));
            let (x, product) = ROUND_TRIPS[expected.len() % ROUND_TRIPS.len()];
            round_trips.push(shader.m.i32(x));
            let converted = (u32::from(nearest) << 16 | u32::from(trunc)) | sign | (sign >> 16);
            expected.push([converted, product]);
        }
    }
    let ty = shader.m.array(inputs.len() as u32, shader.t.i32);
    let data = shader.m.aggregate(ty, &inputs);
    let table = shader.m.constant_global("source_bits", data);
    let zero = shader.m.i32(0);
    let lane = shader.op(c, "threadId.i32", Attr::ReadNone, shader.t.i32, 93, &[zero]);
    let at = shader.m.element(c, table, lane);
    let bits = shader.m.load(c, at);
    let f = shader.m.cast(c, Cast::Bitcast, bits, shader.t.f32);
    let narrow = |s: &mut Shader, f, rtz| {
        let verified = if rtz { native_zero } else { native_nearest };
        if verified {
            s.narrow_native(c, f, rtz)
        } else {
            s.narrow_exact(c, f, rtz, false)
        }
    };
    let n = narrow(&mut shader, f, false);
    let z = narrow(&mut shader, f, true);
    let sixteen = shader.m.i32(16);
    let n = shader.m.bin(c, Bin::Shl, n, sixteen);
    let packed = shader.m.bin(c, Bin::Or, n, z);
    let data = shader.m.aggregate(ty, &round_trips);
    let table = shader.m.constant_global("round_trip_inputs", data);
    let at = shader.m.element(c, table, lane);
    let x = shader.m.load(c, at);
    let f32_ty = shader.t.f32;
    let x = shader.op(c, "legacyF16ToF32", Attr::ReadNone, f32_ty, 131, &[x]);
    let one = shader.m.f32(1.0_f32.to_bits());
    let reciprocal = shader.m.bin(c, Bin::SDiv, one, x);
    let mut product = |toward_zero| {
        let half = narrow(&mut shader, reciprocal, toward_zero);
        let value = shader.op(c, "legacyF16ToF32", Attr::ReadNone, f32_ty, 131, &[half]);
        let result = shader.m.bin(c, Bin::Mul, x, value);
        narrow(&mut shader, result, toward_zero)
    };
    let nearest = product(false);
    let trunc = product(true);
    let nearest = shader.m.bin(c, Bin::Shl, nearest, sixteen);
    let composed = shader.m.bin(c, Bin::Or, nearest, trunc);
    let target = shader.root_uav_handle(0);
    let three = shader.m.i32(3);
    let byte = shader.m.bin(c, Bin::Shl, lane, three);
    let undef = shader.m.undef(shader.t.i32);
    let mask = shader.m.i8(3);
    let align = shader.m.i32(4);
    shader.op(
        c,
        "rawBufferStore.i32",
        Attr::NoUnwind,
        shader.t.void,
        140,
        &[
            target, byte, undef, packed, composed, undef, undef, mask, align,
        ],
    );
    shader.m.terminate(c, Term::Ret);
    (shader.finish(), expected)
}

// Pairs `(a_bits, b_bits)` and expected `[FMax(a, b), FMin(a, b)]` bit patterns
// under RDNA `v_max_f32`/`v_min_f32` semantics (`-0 < +0`, non-NaN preferred).
const MIN_MAX_CASES: &[(u32, u32, u32, u32)] = &[
    (0x0000_0000, 0x8000_0000, 0x0000_0000, 0x8000_0000), // (+0, -0)
    (0x8000_0000, 0x0000_0000, 0x0000_0000, 0x8000_0000), // (-0, +0)
    (0x0000_0000, 0x0000_0000, 0x0000_0000, 0x0000_0000), // (+0, +0)
    (0x8000_0000, 0x8000_0000, 0x8000_0000, 0x8000_0000), // (-0, -0)
    (0x0000_0000, 0x3f80_0000, 0x3f80_0000, 0x0000_0000), // (+0, 1.0)
    (0x8000_0000, 0xbf80_0000, 0x8000_0000, 0xbf80_0000), // (-0, -1.0)
    (0x7fc0_0000, 0x8000_0000, 0x8000_0000, 0x8000_0000), // (qNaN, -0)
    (0x0000_0000, 0x7fc0_0000, 0x0000_0000, 0x0000_0000), // (+0, qNaN)
];

/// Compute probe checking whether DXIL `FMax`/`FMin` preserve signed-zero ordering
/// (`-0 < +0`) on the active device and driver. Output root UAV is `u0, space 1`.
pub fn min_max_probe() -> (Vec<u8>, Vec<[u32; 2]>) {
    let mut shader = Shader::new(false);
    shader.threads = Some([1, 1, 1]);
    let c = shader.entry;
    let mut a_vals = Vec::with_capacity(MIN_MAX_CASES.len());
    let mut b_vals = Vec::with_capacity(MIN_MAX_CASES.len());
    let mut expected = Vec::with_capacity(MIN_MAX_CASES.len());
    for &(a, b, hi, lo) in MIN_MAX_CASES {
        a_vals.push(shader.m.i32(a));
        b_vals.push(shader.m.i32(b));
        expected.push([hi, lo]);
    }
    let ty = shader.m.array(a_vals.len() as u32, shader.t.i32);
    let a_data = shader.m.aggregate(ty, &a_vals);
    let b_data = shader.m.aggregate(ty, &b_vals);
    let a_table = shader.m.constant_global("min_max_a", a_data);
    let b_table = shader.m.constant_global("min_max_b", b_data);
    let zero = shader.m.i32(0);
    let lane = shader.op(c, "threadId.i32", Attr::ReadNone, shader.t.i32, 93, &[zero]);
    let a_ptr = shader.m.element(c, a_table, lane);
    let b_ptr = shader.m.element(c, b_table, lane);
    let a_bits = shader.m.load(c, a_ptr);
    let b_bits = shader.m.load(c, b_ptr);
    let a = shader.m.cast(c, Cast::Bitcast, a_bits, shader.t.f32);
    let b = shader.m.cast(c, Cast::Bitcast, b_bits, shader.t.f32);
    let hi = shader.op(c, "binary.f32", Attr::ReadNone, shader.t.f32, 35, &[a, b]);
    let lo = shader.op(c, "binary.f32", Attr::ReadNone, shader.t.f32, 36, &[a, b]);
    let hi_bits = shader.m.cast(c, Cast::Bitcast, hi, shader.t.i32);
    let lo_bits = shader.m.cast(c, Cast::Bitcast, lo, shader.t.i32);
    let target = shader.root_uav_handle(0);
    let three = shader.m.i32(3);
    let byte = shader.m.bin(c, Bin::Shl, lane, three);
    let undef = shader.m.undef(shader.t.i32);
    let mask = shader.m.i8(3);
    let align = shader.m.i32(4);
    shader.op(
        c,
        "rawBufferStore.i32",
        Attr::NoUnwind,
        shader.t.void,
        140,
        &[
            target, byte, undef, hi_bits, lo_bits, undef, undef, mask, align,
        ],
    );
    shader.m.terminate(c, Term::Ret);
    (shader.finish(), expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Container, FourCC};

    fn features(dxil: &[u8]) -> u64 {
        let c = Container::parse(dxil).unwrap();
        let data = c.part(FourCC::SFI0).unwrap().data;
        u64::from_le_bytes(data.try_into().unwrap())
    }

    #[test]
    fn fallback_probes_keep_the_reference_vectors_without_native_half_alu() {
        let (_, expected) = probe();
        for (dxil, reference) in [exact_probe(), mixed_probe()] {
            assert_eq!(reference, expected);
            assert_eq!(features(&dxil) & 0x4_0000, 0);
        }
    }

    #[test]
    fn only_a_live_native_half_requires_16bit_operations() {
        let (live, expected) = probe();
        assert_ne!(features(&live) & 0x4_0000, 0);
        assert_eq!(expected.len(), 2 * CASES.len());
        // A value dropped by shader optimization must not leave the
        // capability in the container. Validators compare it with the code.
        let mut s = Shader::new(false);
        s.threads = Some([1, 1, 1]);
        let c = s.entry;
        let zero = s.m.i32(0);
        let id = s.op(c, "threadId.i32", Attr::ReadNone, s.t.i32, 93, &[zero]);
        let f = s.m.cast(c, Cast::Bitcast, id, s.t.f32);
        s.narrow_native(c, f, false);
        s.m.terminate(c, Term::Ret);
        if super::super::shader_opt() & super::super::bitcode::opt::DEAD != 0 {
            assert_eq!(features(&s.finish()) & 0x4_0000, 0);
        }
    }

    #[test]
    fn min_max_probe_emits_valid_dxil_without_16bit_ops() {
        let (dxil, expected) = min_max_probe();
        assert_eq!(expected.len(), MIN_MAX_CASES.len());
        assert_eq!(features(&dxil) & 0x4_0000, 0);
    }
}
