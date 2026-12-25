//! Canonical volume-modulus quintessence (`M1`, `M0'`, `M_thaw`) and inflection-point
//! edge inflation (`P4`, `P5`) ODE solvers built on `rusty-SUNDIALS` CVODE BDF (orders 1–5).
//!
//! Uses the G1-verified canonical normalization (PR #3 & PR #4):
//! `v^T K v / M_4^2 = 135/2`, `phi = sqrt(135/2) M_4 ln(rho)`,
//! `x = rho^(-3) = exp(-lambda_s * phi)`, `lambda_s = sqrt(2/15)`,
//! `lambda_0 = 6 * lambda_s = sqrt(24/5)`.

#![forbid(unsafe_code)]

use cvode::{Cvode, Method, Task};
use nvector::SerialVector;

/// G1-verified canonical scaling slope `lambda_s = sqrt(2/15)`.
pub const LAM_S: f64 = 0.365_148_371_670_110_7; // exact sqrt(2.0 / 15.0) checked in tests
/// Asymptotic runaway tail slope `lambda_0 = 6 * lambda_s = sqrt(24/5) > sqrt(3)`.
pub const LAM_0: f64 = 2.190_890_230_020_664_3;
/// Exact upper edge of the 3-term de Sitter window (`49 / 192`).
pub const UPPER_EDGE: f64 = 49.0 / 192.0;
/// G1/PR#4 exact Ewald radial-slice mass ratio `m_rad / H` at `witnessLengths`.
pub const M_RAD_G1_EWALD: f64 = 12.516_866;

/// Fiducial flat matter fraction for pre-data G3 theory curves.
pub const OM0_FID: f64 = 0.30;
/// Secondary matter fraction for sensitivity anchor.
pub const OM0_SENS: f64 = 0.315;
/// Initial integration redshift (`N_ini = -ln(1 + z_ini)`).
pub const Z_INI: f64 = 100.0;

/// Pre-registered theoretical redshift sampling nodes.
pub const Z_NODES: [f64; 16] = [
    0.0, 0.1, 0.2, 0.3, 0.5, 0.7, 0.9, 1.1, 1.3, 1.5, 1.8, 2.0, 2.33, 2.5, 3.0, 5.0,
];

/// Primordial GW transfer constants (standard radiation-era transfer, P5 / D1).
pub const OMEGA_R0_H2: f64 = 4.183_43e-5;
pub const A_S_FID: f64 = 2.1e-9;
pub const F_PIVOT_HZ: f64 = 7.72e-17;
pub const GW_FREQS_NHZ: [f64; 3] = [1.0, 10.0, 100.0];

/// Exact canonical `M1` shape function and log-derivatives `(f, V'/V, V''/V, V'''/V)`.
#[inline]
pub fn m1_shape(phi: f64, delta: f64, lam_s: f64) -> (f64, f64, f64, f64) {
    let u = (-lam_s * phi).exp();
    let a = 1.0 + delta;
    let b = 12.0 / 7.0;
    let c = 0.75;
    let p = a - b * u + c * u * u;
    let norm = (1.0 / 28.0) + delta;
    let u2 = u * u;
    let u6 = u2 * u2 * u2;
    let f = u6 * p / norm;

    let q1 = 6.0 * a - 7.0 * b * u + 8.0 * c * u2;
    let q2 = 36.0 * a - 49.0 * b * u + 64.0 * c * u2;
    let q3 = 216.0 * a - 343.0 * b * u + 512.0 * c * u2;

    let dln_v = -lam_s * (q1 / p);
    let ddv_v = (lam_s * lam_s) * (q2 / p);
    let d3v_v = -(lam_s * lam_s * lam_s) * (q3 / p);
    (f, dln_v, ddv_v, d3v_v)
}

/// Potential callback signature `(f(phi), V'(phi)/V(phi))` for multiplicative potentials `V = V0 * f(phi)`.
#[derive(Debug, Clone)]
pub struct ScalarSolution {
    pub viable: bool,
    pub reason: String,
    pub v0_tilde: f64,
    pub e0_closure_err: f64,
    pub phi_0: f64,
    pub x_0: f64,
    pub w_0: f64,
    pub w_min: f64,
    pub w_max: f64,
    pub w_z: Vec<f64>,
    pub e_z: Vec<f64>,
    pub w0_cpl_eff: f64,
    pub wa_cpl_eff: f64,
    pub cvode_steps: usize,
}

impl ScalarSolution {
    fn failed(reason: &str) -> Self {
        Self {
            viable: false,
            reason: reason.to_string(),
            v0_tilde: f64::NAN,
            e0_closure_err: f64::NAN,
            phi_0: f64::NAN,
            x_0: f64::NAN,
            w_0: f64::NAN,
            w_min: f64::NAN,
            w_max: f64::NAN,
            w_z: Vec::new(),
            e_z: Vec::new(),
            w0_cpl_eff: f64::NAN,
            wa_cpl_eff: f64::NAN,
            cvode_steps: 0,
        }
    }
}

/// Brent's root-finding algorithm on a verified bracket `[a, b]` with `f(a) * f(b) <= 0`.
pub fn brentq<F>(
    mut f: F,
    mut a: f64,
    mut b: f64,
    xtol: f64,
    rtol: f64,
    max_iter: usize,
) -> Result<f64, String>
where
    F: FnMut(f64) -> f64,
{
    let mut fa = f(a);
    let mut fb = f(b);
    if !fa.is_finite() || !fb.is_finite() {
        return Err("non-finite bracket endpoint".into());
    }
    if fa == 0.0 {
        return Ok(a);
    }
    if fb == 0.0 {
        return Ok(b);
    }
    if fa * fb > 0.0 {
        return Err(format!("root not bracketed: f({a})={fa}, f({b})={fb}"));
    }
    let mut c = a;
    let mut fc = fa;
    let mut d = b - a;
    let mut e = d;
    for _ in 0..max_iter {
        if fb * fc > 0.0 {
            c = a;
            fc = fa;
            d = b - a;
            e = d;
        }
        if fc.abs() < fb.abs() {
            a = b;
            b = c;
            c = a;
            fa = fb;
            fb = fc;
            fc = fa;
        }
        let tol = 2.0 * f64::EPSILON * b.abs() + 0.5 * (xtol + rtol * b.abs());
        let xm = 0.5 * (c - b);
        if xm.abs() <= tol || fb == 0.0 {
            return Ok(b);
        }
        if e.abs() >= tol && fa.abs() > fb.abs() {
            let s = fb / fa;
            let (p, q) = if (a - c).abs() <= f64::EPSILON {
                (2.0 * xm * s, 1.0 - s)
            } else {
                let q1 = fa / fc;
                let r = fb / fc;
                (
                    s * (2.0 * xm * q1 * (q1 - r) - (b - a) * (r - 1.0)),
                    (q1 - 1.0) * (r - 1.0) * (s - 1.0),
                )
            };
            let (p, q) = if p > 0.0 { (p, -q) } else { (-p, q) };
            let min1 = 3.0 * xm * q - (tol * q).abs();
            let min2 = (e * q).abs();
            if 2.0 * p < min1.min(min2) {
                e = d;
                d = p / q;
            } else {
                d = xm;
                e = d;
            }
        } else {
            d = xm;
            e = d;
        }
        a = b;
        fa = fb;
        if d.abs() > tol {
            b += d;
        } else if xm > 0.0 {
            b += tol;
        } else {
            b -= tol;
        }
        fb = f(b);
        if !fb.is_finite() {
            return Err("non-finite evaluation inside brentq".into());
        }
    }
    Ok(b)
}

/// Integrate flat FRW + canonical scalar field with multiplicative potential `V_tilde = v0_tilde * f(phi)`
/// using CVODE BDF (orders 1–5) from `n_start` to `n_end`, evaluating at sorted output times `n_outs`.
///
/// If `guard_positive_f` is true (e.g. hilltop `M_thaw`), steps via `Task::OneStep` and aborts
/// cleanly if `f(phi) <= 1e-9` or `x^2 >= 5.95`.
#[allow(clippy::too_many_arguments)]
pub fn integrate_frw_bdf<P>(
    pot_fn: P,
    v0_tilde: f64,
    phi_i: f64,
    om0: f64,
    n_start: f64,
    n_outs_asc: &[f64],
    rtol: f64,
    atol: f64,
    guard_positive_f: bool,
) -> Result<(Vec<(f64, f64)>, usize), String>
where
    P: Fn(f64) -> (f64, f64) + Copy + Send + Sync + 'static,
{
    let rhs = move |n_val: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
        let phi = y[0];
        let x = y[1];
        let denom_k = 1.0 - (x * x) / 6.0;
        if denom_k <= 1e-6 {
            return Err("kinetic ceiling reached".into());
        }
        let (f, dln_v) = pot_fn(phi);
        if f <= 0.0 || !f.is_finite() || !dln_v.is_finite() {
            return Err("non-positive potential".into());
        }
        let vt = v0_tilde * f;
        let om_a = if n_val < 200.0 {
            om0 * (-3.0 * n_val).exp()
        } else {
            0.0
        };
        let e2 = (om_a + vt) / denom_k;
        if e2 <= 0.0 || !e2.is_finite() {
            return Err("non-positive E^2".into());
        }
        let dvt = vt * dln_v;
        yd[0] = x;
        yd[1] = -(3.0 - 0.5 * x * x - 1.5 * om_a / e2) * x - 3.0 * dvt / e2;
        Ok(())
    };

    let mut cv = Cvode::builder(Method::Bdf)
        .rtol(rtol)
        .atol(atol)
        .max_steps(200_000)
        .build(rhs, n_start, SerialVector::from_slice(&[phi_i, 0.0]))
        .map_err(|e| format!("{e:?}"))?;

    let mut results = Vec::with_capacity(n_outs_asc.len());
    if !guard_positive_f {
        for &tout in n_outs_asc {
            if (tout - cv.t()).abs() <= 1e-14 {
                let y = cv.y();
                results.push((y[0], y[1]));
            } else {
                let (_, y) = cv
                    .solve(tout, Task::Normal)
                    .map_err(|e| format!("CVODE solve({tout}): {e:?}"))?;
                results.push((y[0], y[1]));
            }
        }
    } else {
        let mut buf = [0.0_f64; 2];
        for &tout in n_outs_asc {
            while cv.t() < tout - 1e-14 {
                let (t_now, y_now) = cv
                    .solve(tout, Task::OneStep)
                    .map_err(|e| format!("CVODE one-step({tout}): {e:?}"))?;
                let (f_now, _) = pot_fn(y_now[0]);
                if f_now <= 1e-9 || y_now[1] * y_now[1] >= 5.95 {
                    return Err("potential crossed zero or kinetic ceiling".into());
                }
                if t_now >= tout - 1e-14 {
                    break;
                }
            }
            if (cv.t() - tout).abs() <= 1e-13 {
                let y = cv.y();
                results.push((y[0], y[1]));
            } else {
                cv.get_dky(tout, 0, &mut buf)
                    .map_err(|e| format!("CVODE get_dky({tout}): {e:?}"))?;
                let (f_out, _) = pot_fn(buf[0]);
                if f_out <= 1e-9 {
                    return Err("potential crossed zero at output".into());
                }
                results.push((buf[0], buf[1]));
            }
        }
    }
    Ok((results, cv.num_steps()))
}

/// Shoot `V0_tilde > 0` for multiplicative potential `V_tilde = V0_tilde * f(phi)` so `E^2(z=0) = 1`.
pub fn shoot_multiplicative_bdf<P>(
    pot_fn: P,
    phi_i: f64,
    om0: f64,
    rtol: f64,
    atol: f64,
    allow_negative_v: bool,
) -> ScalarSolution
where
    P: Fn(f64) -> (f64, f64) + Copy + Send + Sync + 'static,
{
    let n_ini = -(1.0 + Z_INI).ln();
    let (f_i, _) = pot_fn(phi_i);
    if f_i <= 1e-9 || !f_i.is_finite() {
        return ScalarSolution::failed("nonpositive_initial_potential");
    }

    let residual = |v0: f64| -> f64 {
        match integrate_frw_bdf(
            pot_fn,
            v0,
            phi_i,
            om0,
            n_ini,
            &[0.0],
            rtol,
            atol,
            allow_negative_v,
        ) {
            Ok((pts, _)) => {
                let (phi0, x0) = pts[0];
                if x0 * x0 >= 5.95 {
                    return f64::NAN;
                }
                let (f0, _) = pot_fn(phi0);
                if f0 <= 1e-9 {
                    return if allow_negative_v { -1.0 } else { f64::NAN };
                }
                let e2_0 = (om0 + v0 * f0) / (1.0 - x0 * x0 / 6.0);
                e2_0 - 1.0
            }
            Err(_) => {
                if allow_negative_v {
                    -1.0
                } else {
                    f64::NAN
                }
            }
        }
    };

    let v_guess = (1.0 - om0) / f_i;
    let mut lo = v_guess * 0.25;
    let mut hi = v_guess * 4.0;
    let mut r_lo = residual(lo);
    for _ in 0..18 {
        if r_lo.is_finite() && r_lo < 0.0 {
            break;
        }
        lo *= 0.25;
        r_lo = residual(lo);
    }
    let mut r_hi = residual(hi);
    for _ in 0..18 {
        if r_hi.is_finite() && r_hi > 0.0 {
            break;
        }
        hi *= 4.0;
        r_hi = residual(hi);
    }
    if !r_lo.is_finite() || !r_hi.is_finite() || !(r_lo < 0.0 && r_hi > 0.0) {
        return ScalarSolution::failed("shooting_bracket_failed");
    }

    let v0_star = match brentq(residual, lo, hi, 1e-12, 1e-12, 100) {
        Ok(v) => v,
        Err(_) => return ScalarSolution::failed("brentq_failed"),
    };

    // Merge Z_NODES (ascending N) with 31 CPL projection nodes a in [0.25, 1.0]
    let mut z_ns: Vec<f64> = Z_NODES.iter().map(|z| -(1.0 + z).ln()).collect();
    z_ns.reverse(); // ascending in N (z=5.0 -> z=0.0)
    let a_fit: Vec<f64> = (0..31).map(|i| 0.25 + 0.75 * (i as f64) / 30.0).collect();
    let n_fit: Vec<f64> = a_fit.iter().map(|a| a.ln()).collect();

    let (pts_z_asc, steps) = match integrate_frw_bdf(
        pot_fn,
        v0_star,
        phi_i,
        om0,
        n_ini,
        &z_ns,
        rtol,
        atol,
        allow_negative_v,
    ) {
        Ok(v) => v,
        Err(_) => return ScalarSolution::failed("potential_crossed_zero"),
    };
    let (pts_fit, _) = match integrate_frw_bdf(
        pot_fn,
        v0_star,
        phi_i,
        om0,
        n_ini,
        &n_fit,
        rtol,
        atol,
        allow_negative_v,
    ) {
        Ok(v) => v,
        Err(_) => return ScalarSolution::failed("cpl_fit_integration_failed"),
    };

    let mut w_z = Vec::with_capacity(Z_NODES.len());
    let mut e_z = Vec::with_capacity(Z_NODES.len());
    let mut phi_0 = 0.0;
    let mut x_0 = 0.0;
    for (idx_rev, (&n_val, &(p, x))) in z_ns.iter().zip(pts_z_asc.iter()).enumerate() {
        let (f, _) = pot_fn(p);
        if f <= 1e-9 {
            return ScalarSolution::failed("potential_crossed_zero");
        }
        let vt = v0_star * f;
        let om_a = om0 * (-3.0 * n_val).exp();
        let e2 = (om_a + vt) / (1.0 - x * x / 6.0);
        let k_en = (x * x / 6.0) * e2;
        let w = (k_en - vt) / (k_en + vt);
        w_z.push(w);
        e_z.push(e2.sqrt());
        if idx_rev == z_ns.len() - 1 {
            phi_0 = p;
            x_0 = x;
        }
    }
    w_z.reverse();
    e_z.reverse();

    // Linear least squares for effective CPL w(a) ~ w0 + wa * (1 - a) over a in [0.25, 1.0]
    let mut s1 = 0.0;
    let mut sx = 0.0;
    let mut sxx = 0.0;
    let mut sy = 0.0;
    let mut sxy = 0.0;
    for (&a_val, &(p, x)) in a_fit.iter().zip(pts_fit.iter()) {
        let (f, _) = pot_fn(p);
        let vt = v0_star * f;
        let om_a = om0 * a_val.powi(-3);
        let e2 = (om_a + vt) / (1.0 - x * x / 6.0);
        let k_en = (x * x / 6.0) * e2;
        let w = (k_en - vt) / (k_en + vt);
        let xv = 1.0 - a_val;
        s1 += 1.0;
        sx += xv;
        sxx += xv * xv;
        sy += w;
        sxy += xv * w;
    }
    let det = s1 * sxx - sx * sx;
    let w0_cpl_eff = (sxx * sy - sx * sxy) / det;
    let wa_cpl_eff = (s1 * sxy - sx * sy) / det;

    let w_min = w_z.iter().copied().fold(f64::INFINITY, f64::min);
    let w_max = w_z.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    ScalarSolution {
        viable: true,
        reason: String::new(),
        v0_tilde: v0_star,
        e0_closure_err: (e_z[0] - 1.0).abs(),
        phi_0,
        x_0,
        w_0: w_z[0],
        w_min,
        w_max,
        w_z,
        e_z,
        w0_cpl_eff,
        wa_cpl_eff,
        cvode_steps: steps,
    }
}

/// Shoot additive quadratic trough `V_tilde(psi) = V0_tilde + 0.5 * (m/H_0)^2 / 3 * psi^2`
/// (`M0'` at `m = sqrt(3) H_0` and `P3` heavy control at `m = 12.516866 H_0`).
pub fn shoot_additive_quadratic_bdf(
    m_over_h0: f64,
    psi_i: f64,
    om0: f64,
    rtol: f64,
    atol: f64,
) -> ScalarSolution {
    let n_ini = -(1.0 + Z_INI).ln();
    let c_m = (m_over_h0 * m_over_h0) / 3.0;

    let run = |v0: f64, n_outs: &[f64]| -> Result<(Vec<(f64, f64)>, usize), String> {
        let rhs = move |n_val: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
            let psi = y[0];
            let x = y[1];
            let denom_k = 1.0 - (x * x) / 6.0;
            if denom_k <= 1e-6 {
                return Err("kinetic ceiling".into());
            }
            let vt = v0 + 0.5 * c_m * psi * psi;
            let dvt = c_m * psi;
            let om_a = om0 * (-3.0 * n_val).exp();
            let e2 = (om_a + vt) / denom_k;
            yd[0] = x;
            yd[1] = -(3.0 - 0.5 * x * x - 1.5 * om_a / e2) * x - 3.0 * dvt / e2;
            Ok(())
        };
        let mut cv = Cvode::builder(Method::Bdf)
            .rtol(rtol)
            .atol(atol)
            .max_steps(200_000)
            .build(rhs, n_ini, SerialVector::from_slice(&[psi_i, 0.0]))
            .map_err(|e| format!("{e:?}"))?;
        let mut out = Vec::with_capacity(n_outs.len());
        for &tout in n_outs {
            let (_, y) = cv.solve(tout, Task::Normal).map_err(|e| format!("{e:?}"))?;
            out.push((y[0], y[1]));
        }
        Ok((out, cv.num_steps()))
    };

    let residual = |v0: f64| -> f64 {
        match run(v0, &[0.0]) {
            Ok((pts, _)) => {
                let (psi0, x0) = pts[0];
                let vt0 = v0 + 0.5 * c_m * psi0 * psi0;
                let e2_0 = (om0 + vt0) / (1.0 - x0 * x0 / 6.0);
                e2_0 - 1.0
            }
            Err(_) => f64::NAN,
        }
    };

    let mut lo = 0.01_f64;
    let mut hi = 2.0_f64;
    while residual(lo) > 0.0 && lo > 1e-10 {
        lo *= 0.25;
    }
    while residual(hi) < 0.0 && hi < 1e4 {
        hi *= 2.0;
    }
    let v0_star = match brentq(residual, lo, hi, 1e-12, 1e-12, 100) {
        Ok(v) => v,
        Err(_) => return ScalarSolution::failed("quadratic_shooting_failed"),
    };

    let mut z_ns: Vec<f64> = Z_NODES.iter().map(|z| -(1.0 + z).ln()).collect();
    z_ns.reverse();
    let (pts, steps) = match run(v0_star, &z_ns) {
        Ok(v) => v,
        Err(_) => return ScalarSolution::failed("quadratic_integration_failed"),
    };

    let mut w_z = Vec::with_capacity(Z_NODES.len());
    let mut e_z = Vec::with_capacity(Z_NODES.len());
    let (mut phi_0, mut x_0) = (0.0, 0.0);
    for (idx, (&n_val, &(psi, x))) in z_ns.iter().zip(pts.iter()).enumerate() {
        let vt = v0_star + 0.5 * c_m * psi * psi;
        let om_a = om0 * (-3.0 * n_val).exp();
        let e2 = (om_a + vt) / (1.0 - x * x / 6.0);
        let k_en = (x * x / 6.0) * e2;
        w_z.push((k_en - vt) / (k_en + vt));
        e_z.push(e2.sqrt());
        if idx == z_ns.len() - 1 {
            phi_0 = psi;
            x_0 = x;
        }
    }
    w_z.reverse();
    e_z.reverse();
    let w_min = w_z.iter().copied().fold(f64::INFINITY, f64::min);
    let w_max = w_z.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    ScalarSolution {
        viable: true,
        reason: String::new(),
        v0_tilde: v0_star,
        e0_closure_err: (e_z[0] - 1.0).abs(),
        phi_0,
        x_0,
        w_0: w_z[0],
        w_min,
        w_max,
        w_z,
        e_z,
        w0_cpl_eff: f64::NAN,
        wa_cpl_eff: f64::NAN,
        cvode_steps: steps,
    }
}

/// Future deceleration check for `M1` (`N > 0` until `q(N) = 0`) using CVODE `Task::OneStep` + `get_dky`.
#[derive(Debug, Clone)]
pub struct FutureDecel {
    pub decelerates_in_future: bool,
    pub n_decel_crossing: Option<f64>,
    pub q_at_n0: f64,
}

pub fn check_m1_future_deceleration_bdf(
    delta: f64,
    v0_tilde: f64,
    phi0: f64,
    x0: f64,
    om0: f64,
) -> FutureDecel {
    let q_of = |n_val: f64, p: f64, x: f64| -> f64 {
        let (f, _, _, _) = m1_shape(p, delta, LAM_S);
        let vt = v0_tilde * f;
        let om_a = if n_val < 200.0 {
            om0 * (-3.0 * n_val).exp()
        } else {
            0.0
        };
        let e2 = (om_a + vt) / (1.0 - x * x / 6.0);
        let om_m = if e2 > 0.0 { om_a / e2 } else { 0.0 };
        -1.0 + 1.5 * om_m + 0.5 * x * x
    };

    let q0 = q_of(0.0, phi0, x0);
    if q0 >= 0.0 {
        return FutureDecel {
            decelerates_in_future: true,
            n_decel_crossing: Some(0.0),
            q_at_n0: q0,
        };
    }

    let rhs = move |n_val: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
        let p = y[0];
        let x = y[1];
        let (f, dln_v, _, _) = m1_shape(p, delta, LAM_S);
        let vt = v0_tilde * f;
        let om_a = if n_val < 200.0 {
            om0 * (-3.0 * n_val).exp()
        } else {
            0.0
        };
        let e2 = (om_a + vt) / (1.0 - x * x / 6.0);
        yd[0] = x;
        yd[1] = -(3.0 - 0.5 * x * x - 1.5 * om_a / e2) * x - 3.0 * (vt * dln_v) / e2;
        Ok(())
    };

    let n_horizon = (1.8 * std::f64::consts::PI / (22.4 * delta.sqrt()) + 30.0).clamp(30.0, 400.0);
    let mut cv = match Cvode::builder(Method::Bdf)
        .rtol(1e-9)
        .atol(1e-11)
        .max_steps(200_000)
        .build(rhs, 0.0, SerialVector::from_slice(&[phi0, x0]))
    {
        Ok(s) => s,
        Err(_) => {
            return FutureDecel {
                decelerates_in_future: false,
                n_decel_crossing: None,
                q_at_n0: q0,
            };
        }
    };

    let mut t_prev = 0.0;
    while cv.t() < n_horizon {
        let (t_now, y_now) = match cv.solve(n_horizon, Task::OneStep) {
            Ok(v) => v,
            Err(_) => break,
        };
        let q_now = q_of(t_now, y_now[0], y_now[1]);
        if q_now >= 0.0 {
            // Refine crossing inside [t_prev, t_now] via CVODE Nordsieck interpolation get_dky
            let mut lo = t_prev;
            let mut hi = t_now;
            let mut buf = [0.0_f64; 2];
            for _ in 0..50 {
                let mid = 0.5 * (lo + hi);
                if cv.get_dky(mid, 0, &mut buf).is_err() {
                    break;
                }
                if q_of(mid, buf[0], buf[1]) >= 0.0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return FutureDecel {
                decelerates_in_future: true,
                n_decel_crossing: Some(0.5 * (lo + hi)),
                q_at_n0: q0,
            };
        }
        t_prev = t_now;
    }

    FutureDecel {
        decelerates_in_future: false,
        n_decel_crossing: None,
        q_at_n0: q0,
    }
}

/// Adaptive Simpson quadrature for potential slow-roll e-fold integral diagnostic.
fn simpson_adaptive<F>(f: &F, a: f64, b: f64, eps: f64, depth: usize) -> f64
where
    F: Fn(f64) -> f64,
{
    #[allow(clippy::too_many_arguments)]
    fn rec<F: Fn(f64) -> f64>(
        f: &F,
        a: f64,
        b: f64,
        fa: f64,
        fm: f64,
        fb: f64,
        whole: f64,
        eps: f64,
        depth: usize,
    ) -> f64 {
        let m = 0.5 * (a + b);
        let lm = 0.5 * (a + m);
        let rm = 0.5 * (m + b);
        let flm = f(lm);
        let frm = f(rm);
        let left = (m - a) * (fa + 4.0 * flm + fm) / 6.0;
        let right = (b - m) * (fm + 4.0 * frm + fb) / 6.0;
        let delta = left + right - whole;
        if depth == 0 || delta.abs() <= 15.0 * eps {
            left + right + delta / 15.0
        } else {
            rec(f, a, m, fa, flm, fm, left, 0.5 * eps, depth - 1)
                + rec(f, m, b, fm, frm, fb, right, 0.5 * eps, depth - 1)
        }
    }
    let m = 0.5 * (a + b);
    let fa = f(a);
    let fm = f(m);
    let fb = f(b);
    let whole = (b - a) * (fa + 4.0 * fm + fb) / 6.0;
    rec(f, a, b, fa, fm, fb, whole, eps, depth)
}

#[derive(Debug, Clone)]
pub struct InflationAtN {
    pub n_target: usize,
    pub status: String,
    pub phi_n: f64,
    pub eps1: f64,
    pub eps2: f64,
    pub ns_kg: f64,
    pub r_kg: f64,
    pub alpha_s_kg: f64,
    pub ns_psr_at_phin: f64,
    pub r_psr_at_phin: f64,
    pub alpha_s_psr_at_phin: f64,
    pub phi_n_pure_psr: Option<f64>,
    pub ns_pure_psr: Option<f64>,
    pub r_pure_psr: Option<f64>,
    pub alpha_s_pure_psr: Option<f64>,
    pub omega_gw_h2: [f64; 3], // 1, 10, 100 nHz
}

#[derive(Debug, Clone)]
pub struct EdgeInflationPoint {
    pub delta: f64,
    pub log10_delta: f64,
    pub phi_left_sr: Option<f64>,
    pub phi_end_sr: Option<f64>,
    pub phi_end_kg: f64,
    pub n_tot_psr: Option<f64>,
    pub n_tot_kg: f64,
    pub observables: Vec<InflationAtN>,
}

/// Exact Klein-Gordon + Friedmann Hubble-flow edge inflation via CVODE BDF 1–5 (with optional PSR diagnostic).
pub fn compute_edge_inflation_bdf(
    delta: f64,
    n_targets: &[usize],
    lam_s: f64,
    include_psr: bool,
) -> Result<EdgeInflationPoint, String> {
    let n_asymp = std::f64::consts::PI / (168.0 * lam_s * lam_s * delta.sqrt());
    // Non-overshoot plateau attractor initial point (invariant on ns(N) to < 5e-9 for phi_init in [-0.15, -0.05])
    let phi_init = -0.10 * (LAM_S / lam_s);
    let (_, dln_v0, _, _) = m1_shape(phi_init, delta, lam_s);
    let x_init = dln_v0.abs().min(0.5);

    let make_rhs = move || {
        move |_n_val: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
            let phi = y[0];
            let x = y[1];
            let (_, dln_v, _, _) = m1_shape(phi, delta, lam_s);
            yd[0] = x;
            yd[1] = -(3.0 - 0.5 * x * x) * (x + dln_v);
            Ok(())
        }
    };

    let n_max_span = (2.0 * n_asymp + 50.0).max(300.0);
    let mut cv = Cvode::builder(Method::Bdf)
        .rtol(1e-11)
        .atol(1e-13)
        .max_steps(300_000)
        .build(
            make_rhs(),
            0.0,
            SerialVector::from_slice(&[phi_init, x_init]),
        )
        .map_err(|e| format!("{e:?}"))?;

    let mut t_prev = 0.0;
    let mut n_tot_kg = None;
    let mut phi_end_kg = f64::NAN;
    while cv.t() < n_max_span {
        let (t_now, y_now) = cv
            .solve(n_max_span, Task::OneStep)
            .map_err(|e| format!("CVODE inflation step: {e:?}"))?;
        if 0.5 * y_now[1] * y_now[1] >= 1.0 {
            let mut lo = t_prev;
            let mut hi = t_now;
            let mut buf = [0.0_f64; 2];
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                cv.get_dky(mid, 0, &mut buf).map_err(|e| format!("{e:?}"))?;
                if 0.5 * buf[1] * buf[1] >= 1.0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let t_end = 0.5 * (lo + hi);
            cv.get_dky(t_end, 0, &mut buf)
                .map_err(|e| format!("{e:?}"))?;
            n_tot_kg = Some(t_end);
            phi_end_kg = buf[0];
            break;
        }
        t_prev = t_now;
    }
    let n_tot_kg = n_tot_kg.ok_or_else(|| format!("inflation did not end for delta={delta}"))?;

    // Optional PSR diagnostic
    let (phi_left_sr, phi_end_sr, n_tot_psr) = if include_psr {
        let pl = brentq(
            |p| m1_shape(p, delta, lam_s).1.abs() - 2.0_f64.sqrt(),
            -3.0,
            0.0,
            1e-12,
            1e-12,
            100,
        )?;
        let pe = brentq(
            |p| m1_shape(p, delta, lam_s).1.abs() - 2.0_f64.sqrt(),
            0.0,
            3.0,
            1e-12,
            1e-12,
            100,
        )?;
        let ntot = simpson_adaptive(
            &|p| 1.0 / m1_shape(p, delta, lam_s).1.abs(),
            pl,
            pe,
            1e-10,
            22,
        );
        (Some(pl), Some(pe), Some(ntot))
    } else {
        (None, None, None)
    };

    if !n_tot_kg.is_finite() {
        return Err(format!("Non-finite N_tot_KG={n_tot_kg} for delta={delta}"));
    }

    // Second clean CVODE pass directly to sorted target times `n_tot_kg - Nt`
    let mut valid_targets: Vec<(usize, f64)> = n_targets
        .iter()
        .copied()
        .filter(|&nt| n_tot_kg > (nt as f64) + 2.0)
        .map(|nt| (nt, n_tot_kg - (nt as f64)))
        .collect();
    valid_targets.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut states_by_n: Vec<(usize, f64, f64)> = Vec::new();
    if !valid_targets.is_empty() {
        let mut cv2 = Cvode::builder(Method::Bdf)
            .rtol(1e-11)
            .atol(1e-13)
            .max_steps(300_000)
            .build(
                make_rhs(),
                0.0,
                SerialVector::from_slice(&[phi_init, x_init]),
            )
            .map_err(|e| format!("{e:?}"))?;
        for (nt, t_out) in valid_targets {
            let (_, y) = cv2
                .solve(t_out, Task::Normal)
                .map_err(|e| format!("CVODE inflation target N={nt}: {e:?}"))?;
            states_by_n.push((nt, y[0], y[1]));
        }
    }

    let mut observables = Vec::with_capacity(n_targets.len());
    for &nt in n_targets {
        let found = states_by_n.iter().find(|s| s.0 == nt).copied();
        let Some((_, phi_n, x_n)) = found else {
            observables.push(InflationAtN {
                n_target: nt,
                status: "insufficient_efolds".to_string(),
                phi_n: f64::NAN,
                eps1: f64::NAN,
                eps2: f64::NAN,
                ns_kg: f64::NAN,
                r_kg: f64::NAN,
                alpha_s_kg: f64::NAN,
                ns_psr_at_phin: f64::NAN,
                r_psr_at_phin: f64::NAN,
                alpha_s_psr_at_phin: f64::NAN,
                phi_n_pure_psr: None,
                ns_pure_psr: None,
                r_pure_psr: None,
                alpha_s_pure_psr: None,
                omega_gw_h2: [f64::NAN; 3],
            });
            continue;
        };

        let (_, dln_v, ddv_v, d3v_v) = m1_shape(phi_n, delta, lam_s);
        let eps1 = 0.5 * x_n * x_n;
        let xp = -(3.0 - eps1) * (x_n + dln_v);
        let eps2 = 2.0 * xp / x_n;
        let d_dln_v_dn = (ddv_v - dln_v * dln_v) * x_n;
        let xpp = x_n * xp * (x_n + dln_v) - (3.0 - eps1) * (xp + d_dln_v_dn);
        let deps2_dn = 2.0 * (xpp * x_n - xp * xp) / (x_n * x_n);

        let ns_kg = 1.0 - 2.0 * eps1 - eps2;
        let r_kg = 16.0 * eps1;
        let alpha_s_kg = -2.0 * eps1 * eps2 - deps2_dn;

        let eps_v = 0.5 * dln_v * dln_v;
        let eta_v = ddv_v;
        let xi2_v = dln_v * d3v_v;
        let ns_psr_at_phin = 1.0 - 6.0 * eps_v + 2.0 * eta_v;
        let r_psr_at_phin = 16.0 * eps_v;
        let alpha_s_psr_at_phin = 16.0 * eps_v * eta_v - 24.0 * eps_v * eps_v - 2.0 * xi2_v;

        let nt_tilt = -r_kg / 8.0;
        let mut omega_gw_h2 = [0.0; 3];
        for (i, &f_nhz) in GW_FREQS_NHZ.iter().enumerate() {
            let f_hz = f_nhz * 1e-9;
            omega_gw_h2[i] =
                (3.0 / 128.0) * OMEGA_R0_H2 * r_kg * A_S_FID * (f_hz / F_PIVOT_HZ).powf(nt_tilt);
        }

        let (phi_sr_opt, ns_sr_opt, r_sr_opt, as_sr_opt) =
            if let (Some(pl), Some(pe), Some(ntot)) = (phi_left_sr, phi_end_sr, n_tot_psr) {
                if ntot > (nt as f64) + 1.0 {
                    let psr = brentq(
                        |p| {
                            simpson_adaptive(
                                &|q| 1.0 / m1_shape(q, delta, lam_s).1.abs(),
                                p,
                                pe,
                                1e-9,
                                20,
                            ) - (nt as f64)
                        },
                        pl,
                        pe,
                        1e-10,
                        1e-10,
                        80,
                    )?;
                    let (_, dl, dd, d3) = m1_shape(psr, delta, lam_s);
                    let ev = 0.5 * dl * dl;
                    (
                        Some(psr),
                        Some(1.0 - 6.0 * ev + 2.0 * dd),
                        Some(16.0 * ev),
                        Some(16.0 * ev * dd - 24.0 * ev * ev - 2.0 * dl * d3),
                    )
                } else {
                    (None, None, None, None)
                }
            } else {
                (None, None, None, None)
            };

        observables.push(InflationAtN {
            n_target: nt,
            status: "ok".to_string(),
            phi_n,
            eps1,
            eps2,
            ns_kg,
            r_kg,
            alpha_s_kg,
            ns_psr_at_phin,
            r_psr_at_phin,
            alpha_s_psr_at_phin,
            phi_n_pure_psr: phi_sr_opt,
            ns_pure_psr: ns_sr_opt,
            r_pure_psr: r_sr_opt,
            alpha_s_pure_psr: as_sr_opt,
            omega_gw_h2,
        });
    }

    Ok(EdgeInflationPoint {
        delta,
        log10_delta: delta.log10(),
        phi_left_sr,
        phi_end_sr,
        phi_end_kg,
        n_tot_psr,
        n_tot_kg,
        observables,
    })
}

/// Summary of the 4 positive + 2 negative pre-measurement controls.
#[derive(Debug, Clone)]
pub struct ControlsReport {
    pub pos1_max_w_err: f64,
    pub pos1_max_e_err: f64,
    pub pos2_om_phi_clw: f64,
    pub pos2_err_om_clw: f64,
    pub pos2_w_clw: f64,
    pub pos2_w_vac: f64,
    pub pos2_err_w_vac: f64,
    pub pos3_w0_rtol_1e11: f64,
    pub pos3_w0_rtol_1e9: f64,
    pub pos3_tol_convergence_diff: f64,
    pub pos4_n_tot_psr_1e8: f64,
    pub pos4_n_asymp_1e8: f64,
    pub pos4_rel_err: f64,
    pub neg1_w0_g1: f64,
    pub neg1_w0_wrong_07: f64,
    pub neg1_shift_w0: f64,
    pub neg1_n_tot_wrong: f64,
    pub neg2_n_tot_kg_1e5: f64,
}

pub fn run_all_controls() -> Result<ControlsReport, String> {
    // Verify constant precision
    assert!((LAM_S - (2.0_f64 / 15.0).sqrt()).abs() < 1e-15);
    assert!((LAM_0 - 6.0 * LAM_S).abs() < 1e-15);

    // POS_1: Exact Lambda-CDM limit
    let lcdm = shoot_multiplicative_bdf(|_| (1.0, 0.0), 0.0, OM0_FID, 1e-11, 1e-13, false);
    if !lcdm.viable {
        return Err("POS_1 failed: not viable".into());
    }
    let pos1_max_w_err = lcdm
        .w_z
        .iter()
        .map(|w| (w + 1.0).abs())
        .fold(0.0_f64, f64::max);
    let pos1_max_e_err = Z_NODES
        .iter()
        .zip(lcdm.e_z.iter())
        .map(|(&z, &e)| (e - (OM0_FID * (1.0 + z).powi(3) + (1.0 - OM0_FID)).sqrt()).abs())
        .fold(0.0_f64, f64::max);
    if pos1_max_w_err >= 1e-13 || pos1_max_e_err >= 1e-11 {
        return Err(format!(
            "POS_1 tolerance exceeded: w={pos1_max_w_err:e}, E={pos1_max_e_err:e}"
        ));
    }

    // POS_2: Copeland-Liddle-Wands (1998) scaling attractor for V ~ exp(-LAM_0 phi)
    let exp_pot = |p: f64| ((-LAM_0 * p).exp(), -LAM_0);
    let (pts_clw, _) =
        integrate_frw_bdf(exp_pot, 1.0, 0.0, 0.30, 0.0, &[35.0], 1e-11, 1e-13, false)?;
    let (p_c, x_c) = pts_clw[0];
    let vt_c = (-LAM_0 * p_c).exp();
    let om_a_c = 0.30 * (-3.0 * 35.0_f64).exp();
    let e2_c = (om_a_c + vt_c) / (1.0 - x_c * x_c / 6.0);
    let om_phi_clw = 1.0 - om_a_c / e2_c;
    let k_c = (x_c * x_c / 6.0) * e2_c;
    let w_clw = (k_c - vt_c) / (k_c + vt_c);
    let err_om_clw = (om_phi_clw - 0.625).abs();

    let (pts_vac, _) =
        integrate_frw_bdf(exp_pot, 1.0, 0.0, 0.0, 0.0, &[35.0], 1e-11, 1e-13, false)?;
    let (p_v, x_v) = pts_vac[0];
    let vt_v = (-LAM_0 * p_v).exp();
    let e2_v = vt_v / (1.0 - x_v * x_v / 6.0);
    let k_v = (x_v * x_v / 6.0) * e2_v;
    let w_vac = (k_v - vt_v) / (k_v + vt_v);
    let err_w_vac = (w_vac - 0.6).abs();
    if err_om_clw >= 1e-6 || w_clw.abs() >= 1e-6 || err_w_vac >= 1e-7 {
        return Err(format!(
            "POS_2 failed: err_om={err_om_clw:e}, w_clw={w_clw:e}, err_vac={err_w_vac:e}"
        ));
    }

    // POS_3: CVODE tolerance convergence check on benchmark (delta=1e-2, phi_i=0.30)
    let pot_ref = |p: f64| {
        let (f, d, _, _) = m1_shape(p, 1e-2, LAM_S);
        (f, d)
    };
    let r_tight = shoot_multiplicative_bdf(pot_ref, 0.30, OM0_FID, 1e-11, 1e-13, false);
    let r_loose = shoot_multiplicative_bdf(pot_ref, 0.30, OM0_FID, 1e-9, 1e-11, false);
    let tol_diff = r_tight
        .w_z
        .iter()
        .zip(r_loose.w_z.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    if !r_tight.viable || !r_loose.viable || tol_diff >= 1e-7 {
        return Err(format!(
            "POS_3 tolerance convergence failed: diff={tol_diff:e}"
        ));
    }

    // POS_4: Inflection-point analytic asymptotic e-fold check at delta=1e-8
    let inf_d8 = compute_edge_inflation_bdf(1e-8, &[55], LAM_S, true)?;
    let n_asymp_d8 = std::f64::consts::PI / (22.4 * (1e-8_f64).sqrt());
    let n_tot_psr_d8 = inf_d8
        .n_tot_psr
        .ok_or_else(|| "POS_4 missing n_tot_psr".to_string())?;
    let rel_err = (n_tot_psr_d8 - n_asymp_d8).abs() / n_asymp_d8;
    if rel_err >= 1e-3 {
        return Err(format!("POS_4 analytic limit failed: rel_err={rel_err:e}"));
    }

    // NEG_1: Wrong normalization detector (lam_s = 0.7 vs G1 sqrt(2/15))
    let r_g1_0 = shoot_multiplicative_bdf(
        |p| {
            let (f, d, _, _) = m1_shape(p, 1e-2, LAM_S);
            (f, d)
        },
        0.0,
        OM0_FID,
        1e-10,
        1e-12,
        false,
    );
    let r_bad_0 = shoot_multiplicative_bdf(
        |p| {
            let (f, d, _, _) = m1_shape(p, 1e-2, 0.7);
            (f, d)
        },
        0.0,
        OM0_FID,
        1e-10,
        1e-12,
        false,
    );
    let shift_w0 = (r_bad_0.w_0 - r_g1_0.w_0).abs();
    let inf_bad = compute_edge_inflation_bdf(1e-6, &[50], 0.7, false)?;
    if !r_g1_0.viable
        || !r_bad_0.viable
        || shift_w0 <= 0.05
        || inf_bad.observables[0].status != "insufficient_efolds"
    {
        return Err("NEG_1 wrong-normalization detector failed".into());
    }

    // NEG_2: Steep-edge inflation cutoff detector (delta=1e-5 => N_tot_KG < 50)
    let inf_steep = compute_edge_inflation_bdf(1e-5, &[50, 55, 60], LAM_S, false)?;
    if inf_steep.n_tot_kg >= 50.0
        || inf_steep
            .observables
            .iter()
            .any(|o| o.status != "insufficient_efolds")
    {
        return Err("NEG_2 steep cutoff failed".into());
    }

    Ok(ControlsReport {
        pos1_max_w_err,
        pos1_max_e_err,
        pos2_om_phi_clw: om_phi_clw,
        pos2_err_om_clw: err_om_clw,
        pos2_w_clw: w_clw,
        pos2_w_vac: w_vac,
        pos2_err_w_vac: err_w_vac,
        pos3_w0_rtol_1e11: r_tight.w_0,
        pos3_w0_rtol_1e9: r_loose.w_0,
        pos3_tol_convergence_diff: tol_diff,
        pos4_n_tot_psr_1e8: n_tot_psr_d8,
        pos4_n_asymp_1e8: n_asymp_d8,
        pos4_rel_err: rel_err,
        neg1_w0_g1: r_g1_0.w_0,
        neg1_w0_wrong_07: r_bad_0.w_0,
        neg1_shift_w0: shift_w0,
        neg1_n_tot_wrong: inf_bad.n_tot_kg,
        neg2_n_tot_kg_1e5: inf_steep.n_tot_kg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_pre_measurement_controls_pass() {
        let rep = run_all_controls().expect("G3 CVODE BDF controls must pass");
        assert!(rep.pos1_max_w_err < 1e-13);
        assert!(rep.pos2_err_om_clw < 1e-6);
        assert!(rep.pos2_err_w_vac < 1e-7);
        assert!(rep.pos3_tol_convergence_diff < 1e-7);
        assert!(rep.pos4_rel_err < 1e-3);
        assert!(rep.neg1_shift_w0 > 0.05);
        assert!(rep.neg2_n_tot_kg_1e5 < 50.0);
    }

    #[test]
    fn m1_anchor_non_phantom_and_future_deceleration() {
        let sol = shoot_multiplicative_bdf(
            |p| {
                let (f, d, _, _) = m1_shape(p, 1e-2, LAM_S);
                (f, d)
            },
            0.30,
            OM0_FID,
            1e-11,
            1e-13,
            false,
        );
        assert!(sol.viable);
        assert!(sol.w_min >= -1.0 - 1e-12);
        let fut = check_m1_future_deceleration_bdf(1e-2, sol.v0_tilde, sol.phi_0, sol.x_0, OM0_FID);
        assert!(fut.decelerates_in_future);
        assert!(fut.n_decel_crossing.unwrap() > 0.0);
    }

    #[test]
    fn edge_inflation_delta_1e6_satisfies_p4_and_p5() {
        let pt =
            compute_edge_inflation_bdf(1e-6, &[50, 55, 60], LAM_S, true).expect("delta=1e-6 ok");
        assert!(pt.n_tot_kg > 135.0 && pt.n_tot_kg < 145.0);
        for obs in &pt.observables {
            assert_eq!(obs.status, "ok");
            assert!(obs.r_kg < 1e-6, "P4 bound violated: r={}", obs.r_kg);
            for &gw in &obs.omega_gw_h2 {
                assert!(gw < 1e-20, "P5 bound violated: gw={gw}");
            }
        }
    }
}
