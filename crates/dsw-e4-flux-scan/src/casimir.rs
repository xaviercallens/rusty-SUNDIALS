//! Pure-Rust Ewald / Poisson-resummed 5D half-shifted Casimir lattice sum
//! and exact analytic gradient for the OM5 homogeneous potential.
//!
//! Adapted from the mathematical formulation of `OM5.Casimir.latticeSum` and
//! `section5/check_flux_steps.py` in `gbdl/ds-frontier` (MIT License,
//! Copyright (c) G. Bruno De Luca, commit `17e778f1a80e3e3f0ec495c77283360f00e2feb4`).

#![forbid(unsafe_code)]

use std::f64::consts::PI;

/// Euler-Mascheroni constant (exact to > 17 digits).
const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;

/// Exact `Gamma(11/2) = (945 / 32) * sqrt(pi)`.
pub const GAMMA_11_2: f64 = 52.342_777_784_553_52;

/// Exact prefactor `60480 * (2*pi)^3` proven in `OM5.Homogeneous.casimir_prefactor`.
pub fn casimir_prefactor() -> f64 {
    let q = (2.0 * PI).powi(3);
    60_480.0 * q
}

/// Complementary error function `erfc(x)` for `x >= 0`, accurate to ~1e-15.
pub fn erfc_nonneg(x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    let z = x * x;
    if z <= 2.0 {
        // Positive-term Kummer series: erf(x) = (2/sqrt(pi)) * x * exp(-z) * sum (2z)^k / (2k+1)!!
        let two_z = 2.0 * z;
        let mut term = 1.0;
        let mut sum = 1.0;
        for k in 1..40 {
            term *= two_z / (2 * k + 1) as f64;
            sum += term;
            if term <= 1e-17 * sum {
                break;
            }
        }
        let erf_val = (2.0 / PI.sqrt()) * x * (-z).exp() * sum;
        (1.0 - erf_val).max(0.0)
    } else if z > 710.0 {
        0.0
    } else {
        // Modified Lentz continued fraction for erfc(x) = exp(-x^2)/sqrt(pi) * 1/(x + (1/2)/(x + 1/(x + ...)))
        let tiny = 1e-300;
        let mut f = x;
        let mut c = f;
        let mut d = 0.0;
        for k in 1..120 {
            let a_k = 0.5 * k as f64;
            d = x + a_k * d;
            if d.abs() < tiny {
                d = tiny;
            }
            c = x + a_k / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = c * d;
            f *= delta;
            if (delta - 1.0).abs() < 1e-16 {
                break;
            }
        }
        ((-z).exp() / PI.sqrt()) / f
    }
}

/// Returns `(Gamma(11/2, z), Gamma(13/2, z))` for `z >= 0` using the exact
/// half-integer recurrence from `Gamma(1/2, z) = sqrt(pi) * erfc(sqrt(z))`.
pub fn upper_gamma_11_13_half(z: f64) -> (f64, f64) {
    if z <= 0.0 {
        return (GAMMA_11_2, 5.5 * GAMMA_11_2);
    }
    if z > 720.0 {
        return (0.0, 0.0);
    }
    let sz = z.sqrt();
    let ez = (-z).exp();
    let mut g = PI.sqrt() * erfc_nonneg(sz);
    let mut zp = sz * ez; // z^(1/2) * exp(-z)
    for k in 0..5 {
        let s = 0.5 + k as f64;
        g = s * g + zp;
        zp *= z;
    }
    let g11 = g;
    let g13 = 5.5 * g11 + zp;
    (g11, g13)
}

/// Exponential integral `E_1(x)` for `x > 0`, accurate to ~1e-15.
pub fn expn1(x: f64) -> f64 {
    if x <= 0.0 {
        return f64::INFINITY;
    }
    if x > 710.0 {
        return 0.0;
    }
    if x <= 1.5 {
        let mut sum = 0.0;
        let mut pow = 1.0;
        let mut fact = 1.0;
        for k in 1..40 {
            pow *= -x;
            fact *= k as f64;
            let term = pow / (k as f64 * fact);
            sum += term;
            if term.abs() <= 1e-17 * (sum.abs() + 1.0) {
                break;
            }
        }
        -EULER_GAMMA - x.ln() - sum
    } else {
        // Lentz continued fraction: E_1(x) = exp(-x) * 1 / (x + 1 - 1^2/(x + 3 - 2^2/(x + 5 - ...)))
        let tiny = 1e-300;
        let mut b = x + 1.0;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for k in 1..120 {
            let kf = k as f64;
            let a = -kf * kf;
            b += 2.0;
            d = a * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + a / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let del = d * c;
            h *= del;
            if (del - 1.0).abs() < 1e-16 {
                break;
            }
        }
        (-x).exp() * h
    }
}

/// Returns `(E_4(x), E_3(x))` for `x >= 0` using exact recurrence from `E_1(x)`.
pub fn expn4_and_3(x: f64) -> (f64, f64) {
    if x <= 1e-14 {
        // Taylor expansion near 0: E_4(x) = 1/3 - x/2 + x^2/2, E_3(x) = 1/2 - x + ...
        let e3 = 0.5 - x;
        let e4 = (1.0 / 3.0) - 0.5 * x + 0.5 * x * x;
        return (e4, e3);
    }
    if x > 710.0 {
        return (0.0, 0.0);
    }
    let ex = (-x).exp();
    let e1 = expn1(x);
    let e2 = ex - x * e1;
    let e3 = 0.5 * (ex - x * e2);
    let e4 = (1.0 / 3.0) * (ex - x * e3);
    (e4, e3)
}

/// Cached direct and dual integer index sets built for a reference dimensionless
/// lattice matrix `A_ref = diag(U, V, F, W, Z)/D` with twist `-5/6` and shear `dw`.
#[derive(Debug, Clone)]
pub struct EwaldBasis {
    pub scale_d: f64,
    pub split: f64,
    pub exp_cut: f64,
    /// Direct half-shifted vectors `(n_u, n_v, n_t, n_s, n_z)` in `(Z + 1/2)^5`.
    pub direct: Vec<[f64; 5]>,
    /// Dual integer vectors `(k_u, k_v, k_f, k_w, k_z)` and parity sign `(-1)^(sum k)`.
    pub dual: Vec<([f64; 5], f64)>,
}

/// Result of evaluating `latticeSum` and its exact partial derivatives w.r.t.
/// `(ln U, ln V, ln F, ln W, ln Z, dw)`.
#[derive(Debug, Clone, Copy)]
pub struct CasimirEval {
    /// Exact value of `OM5.Casimir.latticeSum(U, V, F, W, Z, dw)`.
    pub sum: f64,
    /// Partial derivatives `[d/d(ln U), d/d(ln V), d/d(ln F), d/d(ln W), d/d(ln Z), d/d(dw)]`.
    pub grad: [f64; 6],
}

impl EwaldBasis {
    /// Construct direct and dual ellipsoids around `(u, v, f, w, z, dw)` with
    /// normalized scale `scale_d = (u*v*f*w*z)^(1/5)` (or explicit scale) and
    /// Ewald splitting `split > 0`, exponential cutoff `exp_cut >= 50.0`.
    pub fn build(
        u: f64,
        v: f64,
        f: f64,
        w: f64,
        z: f64,
        dw: f64,
        split: f64,
        exp_cut: f64,
    ) -> Result<Self, String> {
        if !(u > 0.0 && v > 0.0 && f > 0.0 && w > 0.0 && z > 0.0) {
            return Err("All five winding lengths must be strictly positive".into());
        }
        if !(split > 0.0 && exp_cut >= 30.0) {
            return Err("Invalid Ewald split or cutoff".into());
        }
        let scale_d = (u * v * f * w * z).powf(0.2);
        let us = u / scale_d;
        let vs = v / scale_d;
        let fs = f / scale_d;
        let ws = w / scale_d;
        let zs = z / scale_d;
        let s_min = us.min(vs).min(fs).min(ws).min(zs);
        let s_max = us.max(vs).max(fs).max(ws).max(zs);
        if !s_min.is_finite() || !s_max.is_finite() || s_min <= 0.0 || s_max / s_min > 250.0 {
            return Err(format!(
                "Anisotropic runaway lattice aspect ratio ({:.1} > 250)",
                s_max / s_min.max(1e-300)
            ));
        }
        const MAX_EWALD_VECS: usize = 80_000;
        let alpha = -5.0 / 6.0 * fs + dw * ws; // A[2,3]

        // Direct ellipsoid: ||A n||^2 < r2_dir = exp_cut / split, n in (Z + 1/2)^5.
        let r2_dir = exp_cut / split;
        let r_dir = r2_dir.sqrt();
        // Exact coordinate box bounds from ||A^{-1} row|| * r_dir + 1:
        let lim_u = (r_dir / us + 1.0).ceil() as i64;
        let lim_v = (r_dir / vs + 1.0).ceil() as i64;
        let lim_s = (r_dir / ws + 1.0).ceil() as i64;
        let lim_z = (r_dir / zs + 1.0).ceil() as i64;

        let mut direct = Vec::new();
        // Exact inversion symmetry n <-> -n (all half-integers have nu != 0):
        // iterate only nu > 0 (iu >= 0) and multiply direct sum/gradient by 2.0 in eval().
        for iu in 0..lim_u {
            let nu = iu as f64 + 0.5;
            let vu2 = (us * nu) * (us * nu);
            if vu2 >= r2_dir {
                continue;
            }
            for iv in -lim_v..lim_v {
                let nv = iv as f64 + 0.5;
                let vuv2 = vu2 + (vs * nv) * (vs * nv);
                if vuv2 >= r2_dir {
                    continue;
                }
                for iz in -lim_z..lim_z {
                    let nz = iz as f64 + 0.5;
                    let vuvz2 = vuv2 + (zs * nz) * (zs * nz);
                    if vuvz2 >= r2_dir {
                        continue;
                    }
                    for is in -lim_s..lim_s {
                        let ns = is as f64 + 0.5;
                        let rem = r2_dir - vuvz2 - (ws * ns) * (ws * ns);
                        if rem <= 0.0 {
                            continue;
                        }
                        let reach_t = rem.sqrt() / fs;
                        let center_t = -(alpha * ns) / fs;
                        let it_lo = (center_t - reach_t - 0.5).floor() as i64;
                        let it_hi = (center_t + reach_t - 0.5).ceil() as i64;
                        for it in it_lo..=it_hi {
                            let nt = it as f64 + 0.5;
                            let vf = fs * nt + alpha * ns;
                            if vf * vf < rem {
                                direct.push([nu, nv, nt, ns, nz]);
                                if direct.len() > MAX_EWALD_VECS {
                                    return Err("Direct Ewald lattice exceeded runaway cap".into());
                                }
                            }
                        }
                    }
                }
            }
        }

        // Dual ellipsoid: ||A^{-T} k||^2 < r2_dual = exp_cut * split / pi^2, k in Z^5.
        // Exact inversion symmetry k <-> -k: store k = 0 with weight +1.0, and only
        // lexicographically positive k > 0 with weight 2.0 * (-1)^(sum k).
        let r2_dual = exp_cut * split / (PI * PI);
        let r_dual = r2_dual.sqrt();
        let dlim_u = (r_dual * us + 1.0).ceil() as i64;
        let dlim_v = (r_dual * vs + 1.0).ceil() as i64;
        let dlim_f = (r_dual * fs + 1.0).ceil() as i64;
        let dlim_z = (r_dual * zs + 1.0).ceil() as i64;

        let mut dual = Vec::new();
        for ku in 0..=dlim_u {
            let qu = ku as f64 / us;
            let qu2 = qu * qu;
            if qu2 >= r2_dual {
                continue;
            }
            let kv_start = if ku == 0 { 0 } else { -dlim_v };
            for kv in kv_start..=dlim_v {
                let qv = kv as f64 / vs;
                let quv2 = qu2 + qv * qv;
                if quv2 >= r2_dual {
                    continue;
                }
                let kz_start = if ku == 0 && kv == 0 { 0 } else { -dlim_z };
                for kz in kz_start..=dlim_z {
                    let qz = kz as f64 / zs;
                    let quvz2 = quv2 + qz * qz;
                    if quvz2 >= r2_dual {
                        continue;
                    }
                    let kf_start = if ku == 0 && kv == 0 && kz == 0 {
                        0
                    } else {
                        -dlim_f
                    };
                    for kf in kf_start..=dlim_f {
                        let qf = kf as f64 / fs;
                        let rem = r2_dual - quvz2 - qf * qf;
                        if rem <= 0.0 {
                            continue;
                        }
                        let reach_w = rem.sqrt() * ws;
                        let center_w = -(5.0 / 6.0) * kf as f64 + dw * ws * qf;
                        let mut kw_lo = (center_w - reach_w).floor() as i64;
                        let kw_hi = (center_w + reach_w).ceil() as i64;
                        let first_four_zero = ku == 0 && kv == 0 && kz == 0 && kf == 0;
                        if first_four_zero && kw_lo < 0 {
                            kw_lo = 0;
                        }
                        for kw in kw_lo..=kw_hi {
                            let qw = (kw as f64 + (5.0 / 6.0) * kf as f64) / ws - dw * qf;
                            if qw * qw < rem {
                                let parity = (ku + kv + kf + kw + kz).rem_euclid(2);
                                let phase = if parity == 0 { 1.0 } else { -1.0 };
                                let mult = if first_four_zero && kw == 0 { 1.0 } else { 2.0 };
                                dual.push((
                                    [ku as f64, kv as f64, kf as f64, kw as f64, kz as f64],
                                    mult * phase,
                                ));
                                if dual.len() > MAX_EWALD_VECS {
                                    return Err("Dual Ewald lattice exceeded runaway cap".into());
                                }
                            }
                        }
                    }
                }
            }
        }

        if direct.is_empty() || dual.is_empty() {
            return Err("Empty Ewald direct or dual lattice".into());
        }
        Ok(Self {
            scale_d,
            split,
            exp_cut,
            direct,
            dual,
        })
    }

    /// Evaluate `OM5.Casimir.latticeSum` and its exact partial derivatives w.r.t.
    /// `(ln U, ln V, ln F, ln W, ln Z, dw)` at `(u, v, f, w, z, dw)`.
    pub fn eval(&self, u: f64, v: f64, f: f64, w: f64, z: f64, dw: f64) -> CasimirEval {
        let d = self.scale_d;
        let inv_d = 1.0 / d;
        let us = u * inv_d;
        let vs = v * inv_d;
        let fs = f * inv_d;
        let ws = w * inv_d;
        let zs = z * inv_d;
        let alpha = -5.0 / 6.0 * fs + dw * ws;
        let split = self.split;
        let z_skip = self.exp_cut + 4.0;

        // 1) Direct sum (half-space; factor 2.0 applied at end)
        let mut hv = 0.0;
        let mut hg = [0.0; 6];
        for &[nu, nv, nt, ns, nz] in &self.direct {
            let vu = us * nu;
            let vv = vs * nv;
            let vw = ws * ns;
            let vf = fs * nt + alpha * ns;
            let vz = zs * nz;
            let r2 = vu * vu + vv * vv + vf * vf + vw * vw + vz * vz;
            let z_arg = split * r2;
            if z_arg > z_skip {
                continue;
            }
            let (g11, g13) = upper_gamma_11_13_half(z_arg);
            let inv_r2 = 1.0 / r2;
            let inv_r4 = inv_r2 * inv_r2;
            let r_inv11 = inv_r4 * inv_r4 * inv_r2 * inv_r2.sqrt();
            hv += g11 * r_inv11;
            let hd = -2.0 * g13 * r_inv11 * inv_r2;
            hg[0] += hd * (vu * vu);
            hg[1] += hd * (vv * vv);
            hg[2] += hd * (vf * (vf - dw * vw));
            hg[3] += hd * (vw * (vw + dw * vf));
            hg[4] += hd * (vz * vz);
            hg[5] += hd * (vf * vw);
        }
        hv *= 2.0;
        for g in &mut hg {
            *g *= 2.0;
        }

        // 2) Dual sum (half-space weights already folded into `phase`)
        let inv_us = 1.0 / us;
        let inv_vs = 1.0 / vs;
        let inv_fs = 1.0 / fs;
        let inv_ws = 1.0 / ws;
        let inv_zs = 1.0 / zs;
        let det_a = us * vs * fs * ws * zs;
        let pi25 = PI * PI * PI.sqrt();
        let pref_dual = pi25 * split * split * split / det_a;
        let w_scale = (PI * PI) / split;

        let mut lv = 0.0;
        let mut lg = [0.0; 6];
        for &([ku, kv, kf, kw, kz], w_phase) in &self.dual {
            let qu = ku * inv_us;
            let qv = kv * inv_vs;
            let qf = kf * inv_fs;
            let qw = (kw + (5.0 / 6.0) * kf) * inv_ws - dw * qf;
            let qz = kz * inv_zs;
            let q2 = qu * qu + qv * qv + qf * qf + qw * qw + qz * qz;
            let x_arg = w_scale * q2;
            if x_arg > z_skip {
                continue;
            }
            let (e4, e3) = expn4_and_3(x_arg);
            let fac = w_phase * pref_dual;
            lv += fac * e4;
            let ld = -2.0 * fac * w_scale * e3;
            lg[0] += ld * (-qu * qu);
            lg[1] += ld * (-qv * qv);
            lg[2] += ld * (-qf * qf + dw * qf * qw);
            lg[3] += ld * (-qw * (qw + dw * qf));
            lg[4] += ld * (-qz * qz);
            lg[5] += ld * (-qf * qw);
        }
        // Derivative of 1 / det(A) w.r.t. ln(U, V, F, W, Z):
        for i in 0..5 {
            lg[i] -= lv;
        }

        let norm = 1.0 / (GAMMA_11_2 * d.powi(11));
        let sum = norm * (hv + lv);
        let mut grad = [0.0; 6];
        for i in 0..6 {
            grad[i] = norm * (hg[i] + lg[i]);
        }
        CasimirEval { sum, grad }
    }
}

/// Direct half-shifted box sum over `|n_i + 1/2| <= k_max + 1/2` for cross-validation.
pub fn direct_lattice_sum(u: f64, v: f64, f: f64, w: f64, z: f64, dw: f64, k_max: i64) -> f64 {
    let mut sum = 0.0;
    for iu in -k_max..k_max {
        let nu = iu as f64 + 0.5;
        let u2 = (u * nu) * (u * nu);
        for iv in -k_max..k_max {
            let nv = iv as f64 + 0.5;
            let uv2 = u2 + (v * nv) * (v * nv);
            for iz in -k_max..k_max {
                let nz = iz as f64 + 0.5;
                let uvz2 = uv2 + (z * nz) * (z * nz);
                for is in -k_max..k_max {
                    let ns = is as f64 + 0.5;
                    let ws = w * ns;
                    let uvzw2 = uvz2 + ws * ws;
                    for it in -k_max..k_max {
                        let nt = it as f64 + 0.5;
                        let ft = f * (nt - (5.0 / 6.0) * ns) + dw * ws;
                        let r2 = uvzw2 + ft * ft;
                        sum += r2.powf(-5.5);
                    }
                }
            }
        }
    }
    sum
}
