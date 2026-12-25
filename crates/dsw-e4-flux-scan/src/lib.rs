//! Pure-Rust Gate G5 (E4) integer flux-scan engine for
//! `SocrateAI-Scientific-Cosmology-DeSitterWindow`.
//!
//! Strictly `#![forbid(unsafe_code)]`, zero `unwrap()`/`expect()`/`panic!()`
//! outside `#[cfg(test)]`, zero external C/Fortran dependencies.

#![forbid(unsafe_code)]
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::approx_constant
)]

pub mod casimir;
pub mod potential;
pub mod solver;

use casimir::EwaldBasis;
use potential::{
    E4_EPS_THRESHOLD, EffectiveFluxes, FluxIntegers, L_REF, eval_energy_grad, radial_invariants,
    radial_scale,
};
use solver::{VacuumStatus, find_vacuum};

/// Summary of one pre-scan control check.
#[derive(Debug, Clone)]
pub struct ControlOutcome {
    pub id: String,
    pub passed: bool,
    pub detail: String,
}

/// Run the 4 mandatory pre-scan controls (2 positive + 2 negative, ZERO E4 scan).
pub fn run_prescan_controls() -> Vec<ControlOutcome> {
    let mut out = Vec::new();
    let split = 1.7;
    let exp_cut = 65.0;

    // POS_E4_1: Published witness tuple (g = 79968, g_eff = 79966, n1 = n2 = 2/3)
    // Must reproduce check_minimum.py (V/D_ref = 0.0010068417, H_min > 0.016)
    // and G5 INSTRUCTIONS mandatory positive control: AC/B^2 ~ 0.25107, eps ~ 0.0043 < 1/98.
    let w_flux = FluxIntegers::WITNESS.effective();
    let w_status = find_vacuum(w_flux, [0.0; 10], split, exp_cut);
    let pos1 = match w_status {
        VacuumStatus::DeSitter(ref sol) => {
            let v_ok = (sol.energy_dref - 0.001_006_841_7).abs() < 1e-6;
            let h_ok = sol.hess_min_eig > 0.016;
            let r_ok = (sol.radial.ratio_zero_shear - 0.251_07).abs() < 3e-4
                && sol.radial.ratio_with_shear > 0.25
                && sol.radial.ratio_with_shear < 49.0 / 192.0;
            let e_ok = (sol.radial.eps_zero_shear - 0.0043).abs() < 5e-4
                && sol.radial.eps_with_shear > 0.0
                && sol.radial.eps_with_shear < E4_EPS_THRESHOLD;
            let ok = v_ok && h_ok && r_ok && e_ok;
            ControlOutcome {
                id: "POS_E4_1_published_witness_79968".into(),
                passed: ok,
                detail: format!(
                    "V/D_ref={:.10}, H_min={:.6}, AC/B^2(0-shear)={:.6} (eps0={:.6}), AC/B^2(10D-shear)={:.6} (eps={:.6} < 1/98={:.6}), grad={:.2e}",
                    sol.energy_dref,
                    sol.hess_min_eig,
                    sol.radial.ratio_zero_shear,
                    sol.radial.eps_zero_shear,
                    sol.radial.ratio_with_shear,
                    sol.radial.eps_with_shear,
                    E4_EPS_THRESHOLD,
                    sol.grad_inf
                ),
            }
        }
        other => ControlOutcome {
            id: "POS_E4_1_published_witness_79968".into(),
            passed: false,
            detail: format!("Expected DeSitter vacuum, got {other:?}"),
        },
    };
    out.push(pos1);

    // POS_E4_2: Exact radial scaling invariance (B3: referenceEnergy_radial)
    // At witnessLengths, scaling (X, Y) -> t^5, (U, V, F, W, Z) -> t^2 for t = 1.07
    // must preserve AC/B^2 identically (< 1e-12) and match A/t^36 - B/t^42 + C/t^48 (< 1e-12).
    let pos2 = match (
        EwaldBasis::build(
            L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0, split, exp_cut,
        ),
        {
            let l_sc = radial_scale(&L_REF, 1.07);
            EwaldBasis::build(
                l_sc[2], l_sc[3], l_sc[4], l_sc[5], l_sc[6], 0.0, split, exp_cut,
            )
        },
    ) {
        (Ok(b0), Ok(bt)) => {
            let inv0 = radial_invariants(&L_REF, &[0.0; 3], w_flux, &b0, &b0);
            let l_sc = radial_scale(&L_REF, 1.07);
            let invt = radial_invariants(&l_sc, &[0.0; 3], w_flux, &bt, &bt);
            let ratio_diff = (inv0.ratio_zero_shear - invt.ratio_zero_shear).abs();

            // Check exact B3 identity for inner energy (without Weyl factor):
            // inner(radial(L, t)) = A/t^16 - B/t^22 + C/t^28, and Weyl scales as t^-20 -> t^-36, t^-42, t^-48.
            let t = 1.07_f64;
            let mut x_t = [0.0; 10];
            x_t[0] = 5.0 * t.ln();
            x_t[1] = 5.0 * t.ln();
            for i in 2..7 {
                x_t[i] = 2.0 * t.ln();
            }
            let eg_t = eval_energy_grad(&x_t, w_flux, &bt);
            let b3_rel_err = match eg_t {
                Ok(ev) => {
                    let pred_inner = inv0.a_zero_shear / t.powi(16)
                        - inv0.b_zero_shear / t.powi(22)
                        + inv0.c_zero_shear / t.powi(28);
                    let got_inner = ev.tree_inner - ev.casimir_inner;
                    (got_inner - pred_inner).abs() / pred_inner.abs()
                }
                Err(_) => f64::INFINITY,
            };
            let ok = ratio_diff < 1e-12 && b3_rel_err < 1e-11;
            ControlOutcome {
                id: "POS_E4_2_radial_B3_scaling_invariance".into(),
                passed: ok,
                detail: format!(
                    "ratio(t=1)={:.8}, |dratio|={:.2e}, B3_rel_err={:.2e}",
                    inv0.ratio_zero_shear, ratio_diff, b3_rel_err
                ),
            }
        }
        _ => ControlOutcome {
            id: "POS_E4_2_radial_B3_scaling_invariance".into(),
            passed: false,
            detail: "EwaldBasis build failed".into(),
        },
    };
    out.push(pos2);

    // NEG_E4_1: AdS flux step g = 79856 (quoted in check_flux_steps.py l. 202 as E = -1.15 < 0)
    // Must be classified as AdS (NOT DeSitter) with shear-consistent AC/B^2 < 1/4 (exact AM-GM).
    let mut ads_int = FluxIntegers::WITNESS;
    ads_int.k_g = 79_856 / 8; // 9982 -> g = 79856, g_eff = 79854
    let ads_flux = ads_int.effective();
    let ads_status = find_vacuum(ads_flux, [0.0; 10], split, exp_cut);
    let neg1 = match ads_status {
        VacuumStatus::AdS(ref sol) => {
            let ok = sol.energy_dref < 0.0 && sol.radial.ratio_with_shear < 0.25;
            ControlOutcome {
                id: "NEG_E4_1_ads_rejected_g79856".into(),
                passed: ok,
                detail: format!(
                    "AdS properly rejected: V/D_ref={:.8} (<0), AC/B^2(10D-shear)={:.6} (<0.25), AC/B^2(0-shear)={:.6}",
                    sol.energy_dref, sol.radial.ratio_with_shear, sol.radial.ratio_zero_shear
                ),
            }
        }
        other => ControlOutcome {
            id: "NEG_E4_1_ads_rejected_g79856".into(),
            passed: false,
            detail: format!("Expected AdS rejection at g=79856, got {other:?}"),
        },
    };
    out.push(neg1);

    // NEG_E4_2: Beyond upper merger edge (g = 120000 -> g_eff = 119998)
    // Must NOT be classified as a DeSitter vacuum.
    let mut hi_int = FluxIntegers::WITNESS;
    hi_int.k_g = 120_000 / 8;
    let hi_flux = hi_int.effective();
    let hi_status = find_vacuum(hi_flux, [0.0; 10], split, exp_cut);
    let neg2 = match hi_status {
        VacuumStatus::NotMinimum { ref reason, .. } => ControlOutcome {
            id: "NEG_E4_2_beyond_merger_rejected_g120000".into(),
            passed: true,
            detail: format!("Runaway/no-minimum properly rejected: {reason}"),
        },
        VacuumStatus::DeSitter(ref sol) => ControlOutcome {
            id: "NEG_E4_2_beyond_merger_rejected_g120000".into(),
            passed: false,
            detail: format!("Unexpected DeSitter at g=120000: V={:.4e}", sol.energy_dref),
        },
        VacuumStatus::AdS(ref sol) => ControlOutcome {
            id: "NEG_E4_2_beyond_merger_rejected_g120000".into(),
            passed: false,
            detail: format!("Unexpected AdS at g=120000: V={:.4e}", sol.energy_dref),
        },
    };
    out.push(neg2);

    out
}

/// Evaluate a single effective-flux tuple with an explicit seed (used in continuation scans).
pub fn solve_flux_tuple(
    flux: EffectiveFluxes,
    start_x: [f64; 10],
    split: f64,
    exp_cut: f64,
) -> VacuumStatus {
    find_vacuum(flux, start_x, split, exp_cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::casimir::{direct_lattice_sum, erfc_nonneg, expn4_and_3, upper_gamma_11_13_half};
    use crate::potential::eval_energy_grad;

    #[test]
    fn special_functions_and_ewald_match_certified_arb_witness() {
        // Basic sanity of erfc and expn
        assert!((erfc_nonneg(0.0) - 1.0).abs() < 1e-15);
        assert!((erfc_nonneg(1.0) - 0.157_299_207_050_285_13).abs() < 1e-14);
        assert!((erfc_nonneg(2.5) - 4.069_520_174_449_589e-4).abs() < 1e-15);
        let (e4_0, e3_0) = expn4_and_3(0.0);
        assert!((e4_0 - 1.0 / 3.0).abs() < 1e-15);
        assert!((e3_0 - 0.5).abs() < 1e-15);
        let (g11, g13) = upper_gamma_11_13_half(0.0);
        assert!((g13 / g11 - 5.5).abs() < 1e-14);

        // Ewald split invariance at witnessLengths (split=1.7 vs split=4.0 vs balanced split=PI, exp_cut=48.0)
        let b1 = EwaldBasis::build(
            L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0, 1.7, 65.0,
        )
        .expect("b1");
        let b2 = EwaldBasis::build(
            L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0, 4.0, 85.0,
        )
        .expect("b2");
        let b3 = EwaldBasis::build(
            L_REF[2],
            L_REF[3],
            L_REF[4],
            L_REF[5],
            L_REF[6],
            0.0,
            std::f64::consts::PI,
            48.0,
        )
        .expect("b3");
        let ev1 = b1.eval(L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0);
        let ev2 = b2.eval(L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0);
        let ev3 = b3.eval(L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0);
        let rel_split = (ev1.sum - ev2.sum).abs() / ev1.sum;
        let rel_balanced = (ev1.sum - ev3.sum).abs() / ev1.sum;
        assert!(rel_split < 1e-13, "split rel diff = {rel_split:.3e}");
        assert!(
            rel_balanced < 1e-13,
            "balanced split=PI rel diff = {rel_balanced:.3e}"
        );

        // Compare against Arb-certified interval [1.720530739976e-24, 1.720553916036e-24]
        assert!(
            ev1.sum >= 1.720_530_739_9e-24 && ev1.sum <= 1.720_553_916_1e-24,
            "Ewald sum {:.16e} outside Arb certified interval",
            ev1.sum
        );

        // Compare against direct 5D sum at k_max = 6 (box truncation ~1e-5)
        let dir6 = direct_lattice_sum(L_REF[2], L_REF[3], L_REF[4], L_REF[5], L_REF[6], 0.0, 6);
        let rel_dir = (ev1.sum - dir6).abs() / ev1.sum;
        assert!(rel_dir < 1e-4, "direct k=6 rel diff = {rel_dir:.3e}");
    }

    #[test]
    fn analytic_10d_gradient_matches_central_finite_difference() {
        let flux = FluxIntegers::WITNESS.effective();
        let x0: [f64; 10] = [
            0.001, -0.002, 0.003, -0.001, 0.002, -0.003, 0.001, 1e-5, -2e-5, -5e-4,
        ];
        let lu = L_REF[2] * x0[2].exp();
        let lv = L_REF[3] * x0[3].exp();
        let lf = L_REF[4] * x0[4].exp();
        let lw = L_REF[5] * x0[5].exp();
        let lz = L_REF[6] * x0[6].exp();
        let basis = EwaldBasis::build(lu, lv, lf, lw, lz, x0[9], 1.7, 65.0).expect("basis");
        let eg = eval_energy_grad(&x0, flux, &basis).expect("eg");
        let h = 1e-6;
        for i in 0..10 {
            let mut xp = x0;
            let mut xm = x0;
            xp[i] += h;
            xm[i] -= h;
            let ep = eval_energy_grad(&xp, flux, &basis).expect("ep").energy_dref;
            let em = eval_energy_grad(&xm, flux, &basis).expect("em").energy_dref;
            let fd = (ep - em) / (2.0 * h);
            let err = (eg.grad_dref[i] - fd).abs();
            let scale = fd.abs().max(1.0);
            assert!(
                err / scale < 1e-8,
                "dim {i}: analytic={:.12e}, fd={:.12e}, err={:.3e}",
                eg.grad_dref[i],
                fd,
                err
            );
        }
    }

    #[test]
    fn exact_flux_coset_reproduces_fixed_flux_values() {
        let ef = FluxIntegers::WITNESS.effective();
        assert_eq!(ef.p1, 4);
        assert_eq!(ef.p2, 4);
        assert_eq!(ef.g, 79_968);
        assert_eq!(ef.n1_thirds, 2);
        assert_eq!(ef.n2_thirds, 2);
        assert_eq!(ef.g_eff, 79_966);
    }

    #[test]
    fn all_four_prescan_controls_pass() {
        let res = run_prescan_controls();
        assert_eq!(res.len(), 4);
        for c in &res {
            assert!(c.passed, "Control {} failed: {}", c.id, c.detail);
        }
    }
}
