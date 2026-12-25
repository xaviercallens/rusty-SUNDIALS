//! Pure-Rust 10D damped-Newton / Levenberg-Marquardt stationary-point solver,
//! 4th-order symmetric Hessian, Gaussian elimination with partial pivoting,
//! and Jacobi symmetric eigensolver for Gate G5 (E4).
//!
//! `#![forbid(unsafe_code)]`, zero `unwrap()`/`expect()`/`panic!()` outside tests.

#![forbid(unsafe_code)]

use crate::casimir::{CasimirEval, EwaldBasis};
use crate::potential::{
    eval_energy_grad, eval_energy_grad_with_casimir, radial_invariants, EffectiveFluxes,
    RadialInvariants, L_REF,
};

/// Outcome of attempting to find a strict 10D local minimum for a flux tuple.
#[derive(Debug, Clone)]
pub enum VacuumStatus {
    DeSitter(VacuumSolution),
    AdS(VacuumSolution),
    NotMinimum { reason: String, best_grad_inf: f64 },
}

#[derive(Debug, Clone)]
pub struct VacuumSolution {
    pub x: [f64; 10],
    pub lengths: [f64; 7],
    pub shears: [f64; 3],
    pub energy_dref: f64,
    pub grad_inf: f64,
    pub newton_step_inf: f64,
    pub hess_min_eig: f64,
    pub hess_max_eig: f64,
    pub wilson_b_curv_dref: f64,
    pub radial: RadialInvariants,
    pub iters: usize,
}

/// Solve `A * x = b` for a 10x10 matrix using Gaussian elimination with partial pivoting.
pub fn solve_linear_10x10(mut a: [[f64; 10]; 10], mut b: [f64; 10]) -> Result<[f64; 10], String> {
    for col in 0..10 {
        let mut piv_row = col;
        let mut piv_val = a[col][col].abs();
        for row in (col + 1)..10 {
            let v = a[row][col].abs();
            if v > piv_val {
                piv_val = v;
                piv_row = row;
            }
        }
        if !piv_val.is_finite() || piv_val < 1e-18 {
            return Err("Singular 10x10 linear system".into());
        }
        if piv_row != col {
            a.swap(col, piv_row);
            b.swap(col, piv_row);
        }
        let diag = a[col][col];
        for row in (col + 1)..10 {
            let factor = a[row][col] / diag;
            a[row][col] = 0.0;
            for k in (col + 1)..10 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; 10];
    for row in (0..10).rev() {
        let mut s = b[row];
        for k in (row + 1)..10 {
            s -= a[row][k] * x[k];
        }
        x[row] = s / a[row][row];
        if !x[row].is_finite() {
            return Err("Non-finite solution in 10x10 solve".into());
        }
    }
    Ok(x)
}

/// Compute all 10 eigenvalues of a real symmetric 10x10 matrix via cyclic Jacobi rotations,
/// returned sorted ascending (`eigs[0] <= ... <= eigs[9]`).
pub fn symmetric_eigenvalues_10x10(mut a: [[f64; 10]; 10]) -> Result<[f64; 10], String> {
    for i in 0..10 {
        for j in (i + 1)..10 {
            let avg = 0.5 * (a[i][j] + a[j][i]);
            a[i][j] = avg;
            a[j][i] = avg;
        }
    }
    for _sweep in 0..80 {
        let mut max_off = 0.0_f64;
        for p in 0..9 {
            for q in (p + 1)..10 {
                let apq = a[p][q];
                if apq.abs() > max_off {
                    max_off = apq.abs();
                }
                if apq.abs() <= 1e-15 * (a[p][p].abs() + a[q][q].abs() + 1e-30) {
                    continue;
                }
                let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
                let t = if tau >= 0.0 {
                    1.0 / (tau + (1.0 + tau * tau).sqrt())
                } else {
                    -1.0 / (-tau + (1.0 + tau * tau).sqrt())
                };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;

                let app = a[p][p] - t * apq;
                let aqq = a[q][q] + t * apq;
                a[p][p] = app;
                a[q][q] = aqq;
                a[p][q] = 0.0;
                a[q][p] = 0.0;

                for r in 0..10 {
                    if r == p || r == q {
                        continue;
                    }
                    let arp = a[r][p];
                    let arq = a[r][q];
                    a[r][p] = c * arp - s * arq;
                    a[p][r] = a[r][p];
                    a[r][q] = s * arp + c * arq;
                    a[q][r] = a[r][q];
                }
            }
        }
        if max_off < 1e-14 {
            break;
        }
    }
    let mut eigs = [0.0; 10];
    for i in 0..10 {
        if !a[i][i].is_finite() {
            return Err("Non-finite eigenvalue in Jacobi solver".into());
        }
        eigs[i] = a[i][i];
    }
    eigs.sort_by(f64::total_cmp);
    Ok(eigs)
}

#[inline]
fn col_affects_casimir(col: usize) -> bool {
    matches!(col, 2..=6 | 9)
}

fn eval_casimir_at(x: &[f64; 10], basis: &EwaldBasis) -> CasimirEval {
    basis.eval(
        L_REF[2] * x[2].exp(),
        L_REF[3] * x[3].exp(),
        L_REF[4] * x[4].exp(),
        L_REF[5] * x[5].exp(),
        L_REF[6] * x[6].exp(),
        x[9],
    )
}

/// 2nd-order central-difference symmetric 10x10 Hessian for fast Newton iterations
/// (only 12 Ewald evaluations instead of 40; dims 0, 1, 7, 8 reuse cached Casimir).
fn hessian_10x10_fast(
    x: &[f64; 10],
    flux: EffectiveFluxes,
    basis: &EwaldBasis,
    ce_center: CasimirEval,
    step: f64,
) -> Result<[[f64; 10]; 10], String> {
    let mut h = [[0.0; 10]; 10];
    let inv_2h = 0.5 / step;
    for col in 0..10 {
        let mut xm1 = *x;
        let mut xp1 = *x;
        xm1[col] -= step;
        xp1[col] += step;
        let (gm1, gp1) = if col_affects_casimir(col) {
            (
                eval_energy_grad(&xm1, flux, basis)?.grad_dref,
                eval_energy_grad(&xp1, flux, basis)?.grad_dref,
            )
        } else {
            (
                eval_energy_grad_with_casimir(&xm1, flux, ce_center)?.grad_dref,
                eval_energy_grad_with_casimir(&xp1, flux, ce_center)?.grad_dref,
            )
        };
        for row in 0..10 {
            h[row][col] = (gp1[row] - gm1[row]) * inv_2h;
        }
    }
    for i in 0..10 {
        for j in (i + 1)..10 {
            let avg = 0.5 * (h[i][j] + h[j][i]);
            h[i][j] = avg;
            h[j][i] = avg;
        }
    }
    Ok(h)
}

/// 4th-order central-difference symmetric 10x10 Hessian of `grad_dref`
/// (strict final certification; skips redundant Ewald calls on dims 0, 1, 7, 8).
pub fn hessian_10x10(
    x: &[f64; 10],
    flux: EffectiveFluxes,
    basis: &EwaldBasis,
    step: f64,
) -> Result<[[f64; 10]; 10], String> {
    let ce_center = eval_casimir_at(x, basis);
    let mut h = [[0.0; 10]; 10];
    let inv_12h = 1.0 / (12.0 * step);
    for col in 0..10 {
        let mut xm2 = *x;
        let mut xm1 = *x;
        let mut xp1 = *x;
        let mut xp2 = *x;
        xm2[col] -= 2.0 * step;
        xm1[col] -= step;
        xp1[col] += step;
        xp2[col] += 2.0 * step;

        let (gm2, gm1, gp1, gp2) = if col_affects_casimir(col) {
            (
                eval_energy_grad(&xm2, flux, basis)?.grad_dref,
                eval_energy_grad(&xm1, flux, basis)?.grad_dref,
                eval_energy_grad(&xp1, flux, basis)?.grad_dref,
                eval_energy_grad(&xp2, flux, basis)?.grad_dref,
            )
        } else {
            (
                eval_energy_grad_with_casimir(&xm2, flux, ce_center)?.grad_dref,
                eval_energy_grad_with_casimir(&xm1, flux, ce_center)?.grad_dref,
                eval_energy_grad_with_casimir(&xp1, flux, ce_center)?.grad_dref,
                eval_energy_grad_with_casimir(&xp2, flux, ce_center)?.grad_dref,
            )
        };
        for row in 0..10 {
            h[row][col] = (gm2[row] - 8.0 * gm1[row] + 8.0 * gp1[row] - gp2[row]) * inv_12h;
        }
    }
    for i in 0..10 {
        for j in (i + 1)..10 {
            let avg = 0.5 * (h[i][j] + h[j][i]);
            h[i][j] = avg;
            h[j][i] = avg;
        }
    }
    Ok(h)
}

fn norm_inf(v: &[f64; 10]) -> f64 {
    let mut m = 0.0_f64;
    for &x in v {
        let ax = x.abs();
        if ax > m {
            m = ax;
        }
    }
    m
}

/// Find and strictly validate a 10D stationary point starting from `start_x`.
/// Automatically rebuilds the Ewald basis if lengths drift significantly from the initial seed.
pub fn find_vacuum(
    flux: EffectiveFluxes,
    start_x: [f64; 10],
    split: f64,
    exp_cut: f64,
) -> VacuumStatus {
    let build_basis_at = |x: &[f64; 10]| -> Result<EwaldBasis, String> {
        let lu = L_REF[2] * x[2].exp();
        let lv = L_REF[3] * x[3].exp();
        let lf = L_REF[4] * x[4].exp();
        let lw = L_REF[5] * x[5].exp();
        let lz = L_REF[6] * x[6].exp();
        EwaldBasis::build(lu, lv, lf, lw, lz, x[9], split, exp_cut)
    };

    let mut x = start_x;
    let mut anchor_x = start_x;
    let mut basis = match build_basis_at(&x) {
        Ok(b) => b,
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Basis build failed: {e}"),
                best_grad_inf: f64::INFINITY,
            };
        }
    };

    let h_step = 2e-5;
    let mut lambda_lm = 1e-10_f64;
    let mut best_grad_inf = f64::INFINITY;
    let mut stalled_iters = 0usize;
    let mut converged_iter = 0usize;

    for iter in 0..35 {
        // Guard against runaway directions (e.g. beyond upper merger edge):
        if x[..7].iter().any(|v| v.abs() > 4.5) || x[7..].iter().any(|v| v.abs() > 2.0) {
            return VacuumStatus::NotMinimum {
                reason: format!("Runaway modulus excursion at iter {iter}"),
                best_grad_inf,
            };
        }
        // Refresh Ewald basis if any winding log-length drifted by > 0.15 or shear drifted > 0.05
        let mut drift = (x[9] - anchor_x[9]).abs() * 3.0;
        for i in 2..7 {
            let d = (x[i] - anchor_x[i]).abs();
            if d > drift {
                drift = d;
            }
        }
        if drift > 0.15 {
            match build_basis_at(&x) {
                Ok(b) => {
                    basis = b;
                    anchor_x = x;
                }
                Err(e) => {
                    return VacuumStatus::NotMinimum {
                        reason: format!("Basis rebuild failed at iter {iter}: {e}"),
                        best_grad_inf,
                    };
                }
            }
        }

        let ce_center = eval_casimir_at(&x, &basis);
        let eg = match eval_energy_grad_with_casimir(&x, flux, ce_center) {
            Ok(v) => v,
            Err(e) => {
                return VacuumStatus::NotMinimum {
                    reason: format!("Eval error at iter {iter}: {e}"),
                    best_grad_inf,
                };
            }
        };
        let gnorm = norm_inf(&eg.grad_dref);
        if gnorm < 0.98 * best_grad_inf {
            stalled_iters = 0;
        } else {
            stalled_iters += 1;
        }
        if gnorm < best_grad_inf {
            best_grad_inf = gnorm;
        }
        converged_iter = iter;

        if gnorm < 1e-10 {
            break;
        }
        if stalled_iters >= 8 && gnorm > 1e-5 {
            return VacuumStatus::NotMinimum {
                reason: format!(
                    "Stagnated above stationary point at iter {iter} (grad_inf={gnorm:.3e})"
                ),
                best_grad_inf,
            };
        }

        let hess = match hessian_10x10_fast(&x, flux, &basis, ce_center, h_step) {
            Ok(h) => h,
            Err(e) => {
                return VacuumStatus::NotMinimum {
                    reason: format!("Hessian error at iter {iter}: {e}"),
                    best_grad_inf,
                };
            }
        };

        // Compute damped Newton / LM step minimizing ||grad||_2^2
        let mut rhs = [0.0; 10];
        for i in 0..10 {
            rhs[i] = -eg.grad_dref[i];
        }

        // First try pure Newton step if well-conditioned; else Levenberg-Marquardt damping on H^T H.
        let mut accepted = false;
        let g2_cur: f64 = eg.grad_dref.iter().map(|v| v * v).sum();

        if let Ok(dx_newton) = solve_linear_10x10(hess, rhs) {
            let step_inf = norm_inf(&dx_newton);
            if step_inf.is_finite() && step_inf < 2.0 {
                let mut alpha = 1.0_f64;
                for _bt in 0..12 {
                    let mut x_try = x;
                    for i in 0..10 {
                        x_try[i] += alpha * dx_newton[i];
                    }
                    if let Ok(eg_try) = eval_energy_grad(&x_try, flux, &basis) {
                        let g2_try: f64 = eg_try.grad_dref.iter().map(|v| v * v).sum();
                        if g2_try < g2_cur {
                            x = x_try;
                            lambda_lm = (lambda_lm * 0.3).max(1e-14);
                            accepted = true;
                            break;
                        }
                    }
                    alpha *= 0.5;
                }
            }
        }

        if !accepted {
            // Normal equations (H^T H + lambda * diag) dx = -H^T g
            let mut hth = [[0.0; 10]; 10];
            let mut htg = [0.0; 10];
            for i in 0..10 {
                let mut s = 0.0;
                for k in 0..10 {
                    s += hess[k][i] * eg.grad_dref[k];
                }
                htg[i] = -s;
                for j in 0..10 {
                    let mut m = 0.0;
                    for k in 0..10 {
                        m += hess[k][i] * hess[k][j];
                    }
                    hth[i][j] = m;
                }
            }
            for _lm_try in 0..16 {
                let mut mat = hth;
                for i in 0..10 {
                    mat[i][i] += lambda_lm * (hth[i][i].abs() + 1e-6);
                }
                if let Ok(dx_lm) = solve_linear_10x10(mat, htg) {
                    let step_inf = norm_inf(&dx_lm);
                    if step_inf.is_finite() && step_inf < 1.5 {
                        let mut x_try = x;
                        for i in 0..10 {
                            x_try[i] += dx_lm[i];
                        }
                        if let Ok(eg_try) = eval_energy_grad(&x_try, flux, &basis) {
                            let g2_try: f64 = eg_try.grad_dref.iter().map(|v| v * v).sum();
                            if g2_try < g2_cur {
                                x = x_try;
                                lambda_lm = (lambda_lm * 0.3).max(1e-14);
                                accepted = true;
                                break;
                            }
                        }
                    }
                }
                lambda_lm *= 5.0;
                if lambda_lm > 1e12 {
                    break;
                }
            }
            if !accepted {
                break;
            }
        }
    }

    // Final fresh Ewald basis centered right at the candidate minimum for strict certification
    let final_basis = match build_basis_at(&x) {
        Ok(b) => b,
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Final basis build failed: {e}"),
                best_grad_inf,
            };
        }
    };
    let final_eg = match eval_energy_grad(&x, flux, &final_basis) {
        Ok(v) => v,
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Final eval failed: {e}"),
                best_grad_inf,
            };
        }
    };
    let final_grad_inf = norm_inf(&final_eg.grad_dref);
    if !final_grad_inf.is_finite() || final_grad_inf >= 1e-8 {
        return VacuumStatus::NotMinimum {
            reason: format!("Gradient did not converge below 1e-8 (grad_inf={final_grad_inf:.3e})"),
            best_grad_inf: final_grad_inf.min(best_grad_inf),
        };
    }

    let final_hess = match hessian_10x10(&x, flux, &final_basis, h_step) {
        Ok(h) => h,
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Final Hessian failed: {e}"),
                best_grad_inf: final_grad_inf,
            };
        }
    };
    let eigs = match symmetric_eigenvalues_10x10(final_hess) {
        Ok(e) => e,
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Final eigensolve failed: {e}"),
                best_grad_inf: final_grad_inf,
            };
        }
    };
    let h_min = eigs[0];
    let h_max = eigs[9];
    let eig_floor = (10.0 * f64::EPSILON * h_max.abs()).max(1e-6);
    if !(h_min.is_finite() && h_min > eig_floor) {
        return VacuumStatus::NotMinimum {
            reason: format!("Hessian not strictly positive definite (h_min={h_min:.3e}, floor={eig_floor:.3e})"),
            best_grad_inf: final_grad_inf,
        };
    }

    let newton_step = match solve_linear_10x10(final_hess, final_eg.grad_dref) {
        Ok(s) => norm_inf(&s),
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Final Newton step solve failed: {e}"),
                best_grad_inf: final_grad_inf,
            };
        }
    };
    if !newton_step.is_finite() || newton_step >= 1e-8 {
        return VacuumStatus::NotMinimum {
            reason: format!("Final Newton step too large ({newton_step:.3e})"),
            best_grad_inf: final_grad_inf,
        };
    }
    if !(final_eg.wilson_b_curv_dref.is_finite() && final_eg.wilson_b_curv_dref > 0.0) {
        return VacuumStatus::NotMinimum {
            reason: format!(
                "Wilson-line scalar b=0 unstable (curv={:.3e})",
                final_eg.wilson_b_curv_dref
            ),
            best_grad_inf: final_grad_inf,
        };
    }

    let mut lengths = [0.0; 7];
    for i in 0..7 {
        lengths[i] = L_REF[i] * x[i].exp();
    }
    let shears = [x[7], x[8], x[9]];

    let basis_zero = match EwaldBasis::build(
        lengths[2],
        lengths[3],
        lengths[4],
        lengths[5],
        lengths[6],
        0.0,
        split,
        exp_cut,
    ) {
        Ok(b) => b,
        Err(e) => {
            return VacuumStatus::NotMinimum {
                reason: format!("Zero-shear radial basis build failed: {e}"),
                best_grad_inf: final_grad_inf,
            };
        }
    };
    let radial = radial_invariants(&lengths, &shears, flux, &basis_zero, &final_basis);

    let sol = VacuumSolution {
        x,
        lengths,
        shears,
        energy_dref: final_eg.energy_dref,
        grad_inf: final_grad_inf,
        newton_step_inf: newton_step,
        hess_min_eig: h_min,
        hess_max_eig: h_max,
        wilson_b_curv_dref: final_eg.wilson_b_curv_dref,
        radial,
        iters: converged_iter + 1,
    };

    if sol.energy_dref > 0.0 && sol.radial.in_ds_window {
        VacuumStatus::DeSitter(sol)
    } else {
        VacuumStatus::AdS(sol)
    }
}
