//! Exact `OM5.Homogeneous` flux quantization coset, homogeneous potential,
//! exact analytic 10D gradient, Wilson-line curvature, and radial 3-term
//! de Sitter window invariants `(A, B, C, ratio, eps, eps_mid)`.
//!
//! Adapted from `appendix-f/OM5/Homogeneous.lean` and `VolumeBarrier/check_minimum.py`
//! in `gbdl/ds-frontier` (MIT License, Copyright (c) G. Bruno De Luca,
//! commit `17e778f1a80e3e3f0ec495c77283360f00e2feb4`).

#![forbid(unsafe_code)]

use std::f64::consts::PI;

use crate::casimir::{EwaldBasis, casimir_prefactor};

/// Reference lengths from `OM5.Homogeneous.witnessLengths` (11D Planck units).
pub const L_REF: [f64; 7] = [
    1_681_871.0,
    8_275.79,
    185.290_139,
    122.606_849,
    1_243.453_66,
    93.222_734,
    196.476_972,
];

/// Reference inner energy normalization from `VolumeBarrier/check_minimum.py`.
pub const D_REF: f64 = 2.583_481_266_829_62e-17;

/// Upper edge of the radial m = 6 de Sitter window: `49 / 192`.
pub const WINDOW_UPPER: f64 = 49.0 / 192.0;

/// Lower (Minkowski) edge of the de Sitter window: `1 / 4`.
pub const WINDOW_LOWER: f64 = 0.25;

/// Pre-registered E4 threshold `1 / 98`.
pub const E4_EPS_THRESHOLD: f64 = 1.0 / 98.0;

/// Six integer flux quantum numbers in the exact even coset of `section5/Exact.md` §5:
///   p1  = 4 + 8 * k1
///   p2  = 4 + 8 * k2
///   p1' = 4 + 8 * kp1
///   p2' = 4 + 8 * kp2
///   g   = 8 * k_g
///   p3' = -4/3 + 8 * k3
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluxIntegers {
    pub k1: i64,
    pub k2: i64,
    pub kp1: i64,
    pub kp2: i64,
    pub k_g: i64,
    pub k3: i64,
}

/// Effective mean fluxes `(n1, n2, g_eff)` entering `OM5.Homogeneous` at `c_0 = -8`, `N_T = 4`.
/// `n1 = n1_thirds / 3.0`, `n2 = n2_thirds / 3.0`, and `g_eff` is an exact integer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveFluxes {
    pub p1: i64,
    pub p2: i64,
    pub kp1_val: i64,
    pub kp2_val: i64,
    pub g: i64,
    pub p3p_thirds: i64,
    pub n1_thirds: i64,
    pub n2_thirds: i64,
    pub g_eff: i64,
}

impl FluxIntegers {
    /// Published witness tuple from `arXiv:2612.30255` §4.2 & `OM5.Homogeneous.fixed_flux_values`:
    /// `(p1, p2, p1', p2', g, p3') = (4, 4, -4, -4, 79968, 20/3)` -> `n1 = n2 = 2/3, g_eff = 79966`.
    pub const WITNESS: Self = Self {
        k1: 0,
        k2: 0,
        kp1: -1,
        kp2: -1,
        k_g: 9_996,
        k3: 1,
    };

    /// Compute exact rational effective fluxes `(n1_thirds / 3, n2_thirds / 3, g_eff)`.
    pub fn effective(self) -> EffectiveFluxes {
        let p1 = 4 + 8 * self.k1;
        let p2 = 4 + 8 * self.k2;
        let p1p = 4 + 8 * self.kp1;
        let p2p = 4 + 8 * self.kp2;
        let g = 8 * self.k_g;
        let p3p_thirds = -4 + 24 * self.k3; // p3' = (-4 + 24*k3) / 3

        // Exact integer divisions:
        // p1' = 4*(1 + 2*kp1), p3'_thirds = 4*(-1 + 6*k3) => (p1' * p3'_thirds) is divisible by 16 (hence 8).
        let n1_thirds = 3 * p1 + (p1p * p3p_thirds) / 8;
        let n2_thirds = 3 * p2 + (p2p * p3p_thirds) / 8;
        let g_eff = g - (p1p * p2p) / 8;

        EffectiveFluxes {
            p1,
            p2,
            kp1_val: p1p,
            kp2_val: p2p,
            g,
            p3p_thirds,
            n1_thirds,
            n2_thirds,
            g_eff,
        }
    }
}

impl EffectiveFluxes {
    pub fn n1(self) -> f64 {
        self.n1_thirds as f64 / 3.0
    }

    pub fn n2(self) -> f64 {
        self.n2_thirds as f64 / 3.0
    }

    pub fn g_eff_f64(self) -> f64 {
        self.g_eff as f64
    }
}

/// Radial 3-term de Sitter window invariants computed directly from the Lean bridge
/// formulas (`FrontierBridge.coefA / coefB / coefC` at `b = 0`).
#[derive(Debug, Clone, Copy)]
pub struct RadialInvariants {
    pub a_zero_shear: f64,
    pub b_zero_shear: f64,
    pub c_zero_shear: f64,
    pub ratio_zero_shear: f64,
    pub eps_zero_shear: f64,
    pub eps_mid_zero_shear: f64,
    pub a_with_shear: f64,
    pub b_with_shear: f64,
    pub c_with_shear: f64,
    pub ratio_with_shear: f64,
    pub eps_with_shear: f64,
    pub in_ds_window: bool,
    pub eps_below_1_98: bool,
    pub eps_mid_below_1_98: bool,
}

/// Exact value and 10D gradient of the homogeneous energy in dimensionless `D_REF` units:
/// `E_dimless(x) = exp(-sum(x[0..7])) * (tree_inner - casimir_inner) / D_REF`,
/// where `L_i = L_REF[i] * exp(x[i])` for `i = 0..7` and `(dx, dy, dw) = (x[7], x[8], x[9])`.
#[derive(Debug, Clone, Copy)]
pub struct EnergyGrad {
    pub energy_dref: f64,
    pub grad_dref: [f64; 10],
    pub casimir_inner: f64,
    pub tree_inner: f64,
    pub wilson_b_curv_dref: f64,
}

/// Evaluate exact `OM5.Homogeneous` energy and analytic 10D gradient at `x` (`b = 0`),
/// reusing a pre-evaluated `CasimirEval` (exact whenever `(x[2..7], x[9])` are unchanged).
pub fn eval_energy_grad_with_casimir(
    x: &[f64; 10],
    flux: EffectiveFluxes,
    ce: crate::casimir::CasimirEval,
) -> Result<EnergyGrad, String> {
    let mut l = [0.0; 7];
    let mut sum_log = 0.0;
    for i in 0..7 {
        if !x[i].is_finite() || x[i].abs() > 40.0 {
            return Err("Log-length out of finite bounds".into());
        }
        l[i] = L_REF[i] * x[i].exp();
        sum_log += x[i];
    }
    let (dx, dy, dw) = (x[7], x[8], x[9]);
    if !(dx.is_finite() && dy.is_finite() && dw.is_finite()) {
        return Err("Non-finite shear coordinate".into());
    }

    let [lx, ly, lu, lv, lf, lw, lz] = l;
    let q = (2.0 * PI).powi(3);
    let n1 = flux.n1();
    let n2 = flux.n2();
    let geff = flux.g_eff_f64();

    let a = 4.0 * lf / (lx * ly);
    let ell = 8.0 * q / (lu * lv * lf * lz);
    let r1 = q * n1 / (lx * lv * lw * lz);
    let r2 = q * n2 / (ly * lu * lw * lz);
    let r3 = q * geff / (lx * ly * lf * lz);
    let wall = 2.0 * q / (3.0 * lz * lx * lx * lu * lu);

    let da = [-a, -a, 0.0, 0.0, a, 0.0, 0.0];
    let dell = [0.0, 0.0, -ell, -ell, -ell, 0.0, -ell];
    let dr1 = [-r1, 0.0, 0.0, -r1, 0.0, -r1, -r1];
    let dr2 = [0.0, -r2, -r2, 0.0, 0.0, -r2, -r2];
    let dr3 = [-r3, -r3, 0.0, 0.0, -r3, 0.0, -r3];
    let dwall = [-2.0 * wall, 0.0, -2.0 * wall, 0.0, 0.0, 0.0, -wall];

    let s0 = a - ell;
    let d2 = dx * dx + dy * dy + dw * dw;
    let s1 = r1 - ell * dw * dx;
    let s2 = r2 + ell * dw * dy;
    let s3 = r3 - ell * dx * dy;

    let tree_inner = 0.25 * (s0 * s0 + ell * ell * d2 + s1 * s1 + s2 * s2 + s3 * s3) + wall;

    let mut g_tree = [0.0; 10];
    for i in 0..7 {
        g_tree[i] = 0.5 * s0 * (da[i] - dell[i])
            + 0.5 * ell * d2 * dell[i]
            + 0.5 * s1 * (dr1[i] - dw * dx * dell[i])
            + 0.5 * s2 * (dr2[i] + dw * dy * dell[i])
            + 0.5 * s3 * (dr3[i] - dx * dy * dell[i])
            + dwall[i];
    }
    g_tree[7] = 0.5 * ell * ell * dx - 0.5 * s1 * ell * dw - 0.5 * s3 * ell * dy;
    g_tree[8] = 0.5 * ell * ell * dy + 0.5 * s2 * ell * dw - 0.5 * s3 * ell * dx;
    g_tree[9] = 0.5 * ell * ell * dw - 0.5 * s1 * ell * dx + 0.5 * s2 * ell * dy;

    let cas_pref = casimir_prefactor();
    let casimir_inner = cas_pref * ce.sum;
    let mut g_cas = [0.0; 10];
    g_cas[2] = cas_pref * ce.grad[0];
    g_cas[3] = cas_pref * ce.grad[1];
    g_cas[4] = cas_pref * ce.grad[2];
    g_cas[5] = cas_pref * ce.grad[3];
    g_cas[6] = cas_pref * ce.grad[4];
    g_cas[9] = cas_pref * ce.grad[5];

    let inner = tree_inner - casimir_inner;
    let rescale = (-sum_log).exp() / D_REF;
    let energy_dref = rescale * inner;
    let mut grad_dref = [0.0; 10];
    for i in 0..7 {
        grad_dref[i] = rescale * (g_tree[i] - g_cas[i] - inner);
    }
    for i in 7..10 {
        grad_dref[i] = rescale * (g_tree[i] - g_cas[i]);
    }

    // Exact analytic second derivative w.r.t. Wilson-line scalar b at b = 0:
    let b_curv_inner = 64.0 * q / (lz * lx * lx * ly * ly) + s3 * (16.0 * q / (lx * ly * lf * lz));
    let wilson_b_curv_dref = rescale * b_curv_inner;

    Ok(EnergyGrad {
        energy_dref,
        grad_dref,
        casimir_inner,
        tree_inner,
        wilson_b_curv_dref,
    })
}

/// Evaluate exact `OM5.Homogeneous` energy and analytic 10D gradient at `x` (`b = 0`).
pub fn eval_energy_grad(
    x: &[f64; 10],
    flux: EffectiveFluxes,
    basis: &EwaldBasis,
) -> Result<EnergyGrad, String> {
    for i in 2..7 {
        if !x[i].is_finite() || x[i].abs() > 40.0 {
            return Err("Log-length out of finite bounds".into());
        }
    }
    if !x[9].is_finite() {
        return Err("Non-finite shear coordinate".into());
    }
    let ce = basis.eval(
        L_REF[2] * x[2].exp(),
        L_REF[3] * x[3].exp(),
        L_REF[4] * x[4].exp(),
        L_REF[5] * x[5].exp(),
        L_REF[6] * x[6].exp(),
        x[9],
    );
    eval_energy_grad_with_casimir(x, flux, ce)
}

/// Compute exact radial 3-term invariants `(A, B, C, AC/B^2, eps, eps_mid)` at `(lengths, shears)`.
pub fn radial_invariants(
    lengths: &[f64; 7],
    shears: &[f64; 3],
    flux: EffectiveFluxes,
    basis_zero_shear: &EwaldBasis,
    basis_with_shear: &EwaldBasis,
) -> RadialInvariants {
    let [lx, ly, lu, lv, lf, lw, lz] = *lengths;
    let [dx, dy, dw] = *shears;
    let q = (2.0 * PI).powi(3);
    let n1 = flux.n1();
    let n2 = flux.n2();
    let geff = flux.g_eff_f64();

    let a_scale = 4.0 * lf / (lx * ly);
    let ell = 8.0 * q / (lu * lv * lf * lz);
    let r1 = q * n1 / (lx * lv * lw * lz);
    let r2 = q * n2 / (ly * lu * lw * lz);
    let r3 = q * geff / (lx * ly * lf * lz);
    let wall = 2.0 * q / (3.0 * lz * lx * lx * lu * lu);

    let cas_pref = casimir_prefactor();
    let cas0 = cas_pref * basis_zero_shear.eval(lu, lv, lf, lw, lz, 0.0).sum;
    let cas_s = cas_pref * basis_with_shear.eval(lu, lv, lf, lw, lz, dw).sum;

    // Exact Lean bridge definitions (`FrontierBridge.coefA / coefB / coefC`, zeroShears):
    let a0 = 0.25 * (a_scale - ell).powi(2) + wall;
    let b0 = cas0 - 0.25 * (r1 * r1 + r2 * r2);
    let c0 = 0.25 * r3 * r3;
    let ratio0 = (a0 * c0) / (b0 * b0);
    let eps0 = 4.0 * ratio0 - 1.0;
    let eps_mid0 = (ratio0 - WINDOW_LOWER) / WINDOW_UPPER;

    // Shear-inclusive radial projection at the actual 10D stationary point (dx, dy, dw):
    // By AM-GM, V_total = weyl * (A_s - B_s + C_s) > 0 guarantees B_s < A_s + C_s;
    // at the radial minimum, V > 0 iff 1/4 < A_s * C_s / B_s^2 < 49/192.
    let d2 = dx * dx + dy * dy + dw * dw;
    let s1 = r1 - ell * dw * dx;
    let s2 = r2 + ell * dw * dy;
    let s3 = r3 - ell * dx * dy;
    let as_val = 0.25 * (a_scale - ell).powi(2) + 0.25 * ell * ell * d2 + wall;
    let bs_val = cas_s - 0.25 * (s1 * s1 + s2 * s2);
    let cs_val = 0.25 * s3 * s3;
    let ratios = (as_val * cs_val) / (bs_val * bs_val);
    let epss = 4.0 * ratios - 1.0;
    let eps_mids = (ratios - WINDOW_LOWER) / WINDOW_UPPER;

    let in_ds_window = bs_val > 0.0 && ratios > WINDOW_LOWER && ratios < WINDOW_UPPER;
    let eps_below_1_98 = in_ds_window && epss < E4_EPS_THRESHOLD;
    let eps_mid_below_1_98 = in_ds_window && eps_mids < E4_EPS_THRESHOLD;

    RadialInvariants {
        a_zero_shear: a0,
        b_zero_shear: b0,
        c_zero_shear: c0,
        ratio_zero_shear: ratio0,
        eps_zero_shear: eps0,
        eps_mid_zero_shear: eps_mid0,
        a_with_shear: as_val,
        b_with_shear: bs_val,
        c_with_shear: cs_val,
        ratio_with_shear: ratios,
        eps_with_shear: epss,
        in_ds_window,
        eps_below_1_98,
        eps_mid_below_1_98,
    }
}

/// Apply the exact radial scaling `radial(L, t)` from `FrontierBridge`:
/// `(X, Y) -> t^5 (X, Y)`, `(U, V, F, W, Z) -> t^2 (U, V, F, W, Z)`.
pub fn radial_scale(lengths: &[f64; 7], t: f64) -> [f64; 7] {
    let t5 = t.powi(5);
    let t2 = t * t;
    [
        t5 * lengths[0],
        t5 * lengths[1],
        t2 * lengths[2],
        t2 * lengths[3],
        t2 * lengths[4],
        t2 * lengths[5],
        t2 * lengths[6],
    ]
}
