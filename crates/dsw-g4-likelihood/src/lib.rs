//! Pure-Rust CVODE BDF cosmological likelihood, Recfast recombination, profiled-chi^2
//! optimizer, and pre-measurement synthetic controls for Gate G4 of
//! `SocrateAI-Scientific-Cosmology-DeSitterWindow`.
//!
//! **Zero public observational data are embedded or read by this crate.**
//! All built-in controls use purely theoretical noiseless mocks generated on the fly.

#![forbid(unsafe_code)]

pub mod background;
pub mod likelihood;
pub mod optimize;
pub mod recombination;
pub mod verdict;

use qf_bao_distances::{BaoPoint, BaoQuantity};

use crate::background::{CosmoNuisance, DarkEnergyModel, FlatBackground, RadiationNu};
use crate::likelihood::{
    BaoLikelihood, CmbCompressedPrior, CombinedLikelihood, SnLikelihood, SnPoint,
};
use crate::optimize::{ModelFamily, ProfileFitResult, profile_fit};
use crate::recombination::{RecombinationModel, RecombinationObservables, solve_recombination};
use crate::verdict::{A0pDiagnostic, ModelChi2Set, VoletAVerdict};

/// Summary of all 5 pre-measurement synthetic controls (zero real observational data).
#[derive(Debug, Clone)]
pub struct SyntheticControlReport {
    pub recomb_planck_fiducial: RecombinationObservables,
    pub syn1_lcdm_verdict: VoletAVerdict,
    pub syn1_m0_chi2: f64,
    pub syn2_cpl_verdict: VoletAVerdict,
    pub syn2_chi2: ModelChi2Set,
    pub syn3_m1_verdict: VoletAVerdict,
    pub syn3_chi2: ModelChi2Set,
    pub syn4_m0p_verdict: VoletAVerdict,
    pub syn4_delta_chi2_m0_m0p: f64,
    pub syn5_logic_matrix_pass: bool,
}

/// Build a purely theoretical noiseless mock (BAO + CMB + 1 SN catalog) from a truth cosmology.
/// Uses synthetic representative uncertainties scaled to test decision-threshold discrimination.
pub fn build_synthetic_mock(
    truth_nuis: CosmoNuisance,
    truth_model: DarkEnergyModel,
    rad: RadiationNu,
    recomb_model: RecombinationModel,
    sn_offset_m: f64,
) -> Result<(BaoLikelihood, CmbCompressedPrior, SnLikelihood), String> {
    let bg = FlatBackground::build(truth_nuis, truth_model, rad)?;
    let rec = solve_recombination(&bg, recomb_model)?;

    // Synthetic BAO grid (13 representative points: 1 DV + 6 (DM, DH) pairs, diagonal 0.8% errors)
    let bao_specs: &[(f64, BaoQuantity, f64)] = &[
        (0.30, BaoQuantity::DvOverRd, 0.010),
        (0.51, BaoQuantity::DmOverRd, 0.008),
        (0.51, BaoQuantity::DhOverRd, 0.014),
        (0.71, BaoQuantity::DmOverRd, 0.007),
        (0.71, BaoQuantity::DhOverRd, 0.011),
        (0.93, BaoQuantity::DmOverRd, 0.006),
        (0.93, BaoQuantity::DhOverRd, 0.010),
        (1.32, BaoQuantity::DmOverRd, 0.008),
        (1.32, BaoQuantity::DhOverRd, 0.013),
        (1.48, BaoQuantity::DmOverRd, 0.012),
        (1.48, BaoQuantity::DhOverRd, 0.018),
        (2.33, BaoQuantity::DmOverRd, 0.012),
        (2.33, BaoQuantity::DhOverRd, 0.010),
    ];
    let mut bao_pts = Vec::with_capacity(bao_specs.len());
    let mut bao_cov = vec![vec![0.0_f64; bao_specs.len()]; bao_specs.len()];
    for (i, &(z, q, rel_sig)) in bao_specs.iter().enumerate() {
        let val = match q {
            BaoQuantity::DmOverRd => bg.comoving_distance_mpc(z) / rec.r_d_mpc,
            BaoQuantity::DhOverRd => bg.hubble_distance_mpc(z) / rec.r_d_mpc,
            BaoQuantity::DvOverRd => bg.dv_mpc(z) / rec.r_d_mpc,
        };
        bao_pts.push(BaoPoint {
            z,
            value: val,
            quantity: q,
        });
        let sig = rel_sig * val;
        bao_cov[i][i] = sig * sig;
    }
    let bao = BaoLikelihood::new(bao_pts, &bao_cov)?;

    // Synthetic 3-parameter CMB compressed prior centered on truth with realistic diagonal-scale cov
    let cmb_mean = [rec.theta_star, truth_nuis.omega_b, bg.wbc];
    let cmb_cov = [
        [6.621e-12, 0.0, 0.0],
        [0.0, 2.1344e-8, 0.0],
        [0.0, 0.0, 1.4884e-6],
    ];
    let cmb = CmbCompressedPrior::new(cmb_mean, cmb_cov)?;

    // Synthetic 24-bin SN Hubble diagram across z in [0.02, 1.40], sigma_mu = 0.025 mag
    let sn_zs: &[f64] = &[
        0.02, 0.04, 0.06, 0.09, 0.12, 0.16, 0.20, 0.25, 0.30, 0.36, 0.42, 0.48, 0.55, 0.62, 0.70,
        0.78, 0.86, 0.95, 1.05, 1.15, 1.25, 1.35, 1.45, 1.60,
    ];
    let mut sn_pts = Vec::with_capacity(sn_zs.len());
    let mut sn_cov = vec![vec![0.0_f64; sn_zs.len()]; sn_zs.len()];
    let sig_mu = 0.025;
    for (i, &z) in sn_zs.iter().enumerate() {
        let mu = bg.distance_modulus(z, z) + sn_offset_m;
        sn_pts.push(SnPoint {
            z_cmb: z,
            z_hel: z,
            m_b: mu,
        });
        sn_cov[i][i] = sig_mu * sig_mu;
    }
    let sn = SnLikelihood::new("synthetic_mock_sn", sn_pts, &sn_cov)?;

    Ok((bao, cmb, sn))
}

struct FiveFits {
    chi2: ModelChi2Set,
    m0: ProfileFitResult,
    m1: ProfileFitResult,
    m_thaw: ProfileFitResult,
}

fn fit_all_five(
    like: &CombinedLikelihood<'_>,
    rad: RadiationNu,
    hint: CosmoNuisance,
    max_iter: usize,
) -> Result<FiveFits, String> {
    let f_m0 = profile_fit(ModelFamily::M0Lambda, like, rad, hint, max_iter)?;
    let nuis0 = f_m0.nuisance;
    let ((r_m0p, r_m1), (r_mt, r_cpl)) = rayon::join(
        || {
            rayon::join(
                || profile_fit(ModelFamily::M0pTrough, like, rad, nuis0, max_iter),
                || profile_fit(ModelFamily::M1Edge, like, rad, nuis0, max_iter),
            )
        },
        || {
            rayon::join(
                || profile_fit(ModelFamily::MThawHilltop, like, rad, nuis0, max_iter),
                || profile_fit(ModelFamily::Cpl, like, rad, nuis0, max_iter),
            )
        },
    );
    let f_m0p = r_m0p?;
    let f_m1 = r_m1?;
    let f_mt = r_mt?;
    let f_cpl = r_cpl?;
    let chi2 = ModelChi2Set {
        m0: f_m0.breakdown.chi2_total,
        m0p: f_m0p.breakdown.chi2_total,
        m1: f_m1.breakdown.chi2_total,
        m_thaw: f_mt.breakdown.chi2_total,
        cpl: f_cpl.breakdown.chi2_total,
    };
    Ok(FiveFits {
        chi2,
        m0: f_m0,
        m1: f_m1,
        m_thaw: f_mt,
    })
}

/// Run all 5 pre-measurement synthetic controls (ZERO real data).
pub fn run_synthetic_controls() -> Result<SyntheticControlReport, String> {
    let rad = RadiationNu::standard();
    let recomb_model = RecombinationModel::RecfastBdf;

    // Control 0: First-principles Recfast BDF verification at Planck 2018 fiducial (no data read)
    let fid_nuis = CosmoNuisance {
        omega_m0: (0.02237 + 0.1200 + rad.w_nu_m0) / (0.6736 * 0.6736),
        h: 0.6736,
        omega_b: 0.02237,
    };
    let fid_bg = FlatBackground::build(fid_nuis, DarkEnergyModel::M0Lambda, rad)?;
    let fid_rec = solve_recombination(&fid_bg, recomb_model)?;
    if (fid_rec.z_star - 1090.0).abs() > 1.5
        || (fid_rec.z_drag - 1060.0).abs() > 1.5
        || (fid_rec.r_d_mpc - 147.09).abs() > 0.25
        || (100.0 * fid_rec.theta_star - 1.04109).abs() > 0.0005
    {
        return Err(format!(
            "RecfastBdf fiducial sanity failed: z*={:.3}, zd={:.3}, rd={:.3}, 100theta*={:.6}",
            fid_rec.z_star,
            fid_rec.z_drag,
            fid_rec.r_d_mpc,
            100.0 * fid_rec.theta_star
        ));
    }

    let truth_nuis = CosmoNuisance {
        omega_m0: 0.310,
        h: 0.680,
        omega_b: 0.02235,
    };
    let hint = CosmoNuisance {
        omega_m0: 0.305,
        h: 0.678,
        omega_b: 0.02230,
    };

    // SYN_1: Noiseless Lambda-CDM mock -> MUST give chi2(M0) ~ 0 and verdict A5 (inconclusive)
    let (bao1, cmb1, sn1) = build_synthetic_mock(
        truth_nuis,
        DarkEnergyModel::M0Lambda,
        rad,
        recomb_model,
        -19.25,
    )?;
    let like1_sn = CombinedLikelihood {
        bao: Some(&bao1),
        cmb: Some(&cmb1),
        sn: Some(&sn1),
        recomb_model,
    };
    let like1_nosn = CombinedLikelihood {
        bao: Some(&bao1),
        cmb: Some(&cmb1),
        sn: None,
        recomb_model,
    };
    let f1_sn = fit_all_five(&like1_sn, rad, hint, 100)?;
    let f1_nosn = fit_all_five(&like1_nosn, rad, hint, 80)?;
    let (c1_sn, c1_nosn) = (f1_sn.chi2, f1_nosn.chi2);
    let v1 = VoletAVerdict::classify(&[c1_sn, c1_sn, c1_sn], &c1_nosn);
    if !v1.a5_inconclusive || c1_sn.m0 > 1e-4 {
        return Err(format!(
            "SYN_1 LCDM failed: verdict={}, chi2_M0={:.4e}, nuis={:?}",
            v1.primary_label(),
            c1_sn.m0,
            f1_sn.m0.nuisance
        ));
    }

    // SYN_2: Strong phantom-crossing CPL mock (w0 = -0.60, wa = -1.60) -> MUST trigger A2 (edge refuted)
    // and verify A2 excludes A3!
    let (bao2, cmb2, sn2) = build_synthetic_mock(
        truth_nuis,
        DarkEnergyModel::Cpl {
            w0: -0.60,
            wa: -1.60,
        },
        rad,
        recomb_model,
        -19.30,
    )?;
    let like2_sn = CombinedLikelihood {
        bao: Some(&bao2),
        cmb: Some(&cmb2),
        sn: Some(&sn2),
        recomb_model,
    };
    let like2_nosn = CombinedLikelihood {
        bao: Some(&bao2),
        cmb: Some(&cmb2),
        sn: None,
        recomb_model,
    };
    let f2_sn = fit_all_five(&like2_sn, rad, hint, 110)?;
    let f2_nosn = fit_all_five(&like2_nosn, rad, hint, 90)?;
    let (c2_sn, c2_nosn) = (f2_sn.chi2, f2_nosn.chi2);
    let v2 = VoletAVerdict::classify(&[c2_sn, c2_sn, c2_sn], &c2_nosn);
    if !v2.a2_edge_refuted || v2.a3_edge_supported || c2_sn.cpl > 1e-2 {
        return Err(format!(
            "SYN_2 phantom CPL failed: verdict={}, chi2={:?}",
            v2.primary_label(),
            c2_sn
        ));
    }

    // SYN_3: Canonical M1 edge quintessence mock (delta=1e-1, phi_i=0.05) -> MUST beat M0 by >= 11.83
    // and trigger A3 (NOT A2)
    let (bao3, cmb3, sn3) = build_synthetic_mock(
        truth_nuis,
        DarkEnergyModel::M1Edge {
            log10_delta: -1.0,
            phi_i: 0.05,
        },
        rad,
        recomb_model,
        -19.20,
    )?;
    let like3_sn = CombinedLikelihood {
        bao: Some(&bao3),
        cmb: Some(&cmb3),
        sn: Some(&sn3),
        recomb_model,
    };
    let like3_nosn = CombinedLikelihood {
        bao: Some(&bao3),
        cmb: Some(&cmb3),
        sn: None,
        recomb_model,
    };
    let f3_sn = fit_all_five(&like3_sn, rad, hint, 110)?;
    let f3_nosn = fit_all_five(&like3_nosn, rad, hint, 90)?;
    let (c3_sn, c3_nosn) = (f3_sn.chi2, f3_nosn.chi2);
    let v3 = VoletAVerdict::classify(&[c3_sn, c3_sn, c3_sn], &c3_nosn);
    if !v3.a3_edge_supported || v3.a2_edge_refuted || c3_sn.m1 > 1e-2 {
        return Err(format!(
            "SYN_3 M1 edge failed: verdict={}, chi2={:?}, m1={:?}/{:?}, m_thaw={:?}/{:?}",
            v3.primary_label(),
            c3_sn,
            f3_sn.m1.model,
            f3_sn.m1.nuisance,
            f3_sn.m_thaw.model,
            f3_sn.m_thaw.nuisance,
        ));
    }

    // SYN_4: Displaced M0' trough mock (psi_i = 0.85) -> MUST trigger A0' diagnostic >= 9.00
    let (bao4, cmb4, sn4) = build_synthetic_mock(
        truth_nuis,
        DarkEnergyModel::M0pTrough { psi_i: 0.85 },
        rad,
        recomb_model,
        -19.25,
    )?;
    let like4_sn = CombinedLikelihood {
        bao: Some(&bao4),
        cmb: Some(&cmb4),
        sn: Some(&sn4),
        recomb_model,
    };
    let like4_nosn = CombinedLikelihood {
        bao: Some(&bao4),
        cmb: Some(&cmb4),
        sn: None,
        recomb_model,
    };
    let f4_sn = fit_all_five(&like4_sn, rad, hint, 100)?;
    let f4_nosn = fit_all_five(&like4_nosn, rad, hint, 80)?;
    let (c4_sn, c4_nosn) = (f4_sn.chi2, f4_nosn.chi2);
    let v4 = VoletAVerdict::classify(&[c4_sn, c4_sn, c4_sn], &c4_nosn);
    let dchi2_m0_m0p = c4_sn.m0 - c4_sn.m0p;
    if v4.a0p == A0pDiagnostic::None || c4_sn.m0p > 1e-2 {
        return Err(format!(
            "SYN_4 M0' failed: a0p={:?}, dchi2={dchi2_m0_m0p:.3}, chi2_m0p={:.4e}",
            v4.a0p, c4_sn.m0p
        ));
    }

    // SYN_5: Exhaustive Volet A decision-logic negative controls (3-catalog unanimity + A2 exclusion)
    // 5a: 2 catalogs cross A2 + 1 does not => MUST NOT trigger A2
    let hi_a2 = ModelChi2Set {
        m0: 100.0,
        m0p: 95.0,
        m1: 60.0,
        m_thaw: 61.0,
        cpl: 25.0,
    };
    let lo_a2 = ModelChi2Set {
        m0: 100.0,
        m0p: 95.0,
        m1: 60.0,
        m_thaw: 61.0,
        cpl: 40.0,
    };
    let nosn_hi = ModelChi2Set {
        m0: 30.0,
        m0p: 28.0,
        m1: 15.0,
        m_thaw: 16.0,
        cpl: 10.0,
    };
    let v5a = VoletAVerdict::classify(&[hi_a2, hi_a2, lo_a2], &nosn_hi);
    // 5b: All 3 catalogs cross BOTH A2 (M1-CPL=35>=28.74) AND raw A3 (M0-M1=40>=11.83) => A2 MUST exclude A3 and A4
    let v5b = VoletAVerdict::classify(&[hi_a2, hi_a2, hi_a2], &nosn_hi);
    // 5c: A1 crosses on all 3 SN catalogs (>=28.74) but fails no-SN (<11.83) => A1 MUST NOT trigger
    let nosn_lo = ModelChi2Set {
        m0: 20.0,
        m0p: 19.0,
        m1: 15.0,
        m_thaw: 15.0,
        cpl: 14.0,
    };
    let v5c = VoletAVerdict::classify(&[lo_a2, lo_a2, lo_a2], &nosn_lo);

    let logic_ok = !v5a.a2_edge_refuted
        && v5a.a3_edge_supported
        && v5b.a2_edge_refuted
        && v5b.a1_trough_refuted
        && !v5b.a3_edge_supported
        && !v5b.a4_geometry_gain
        && !v5c.a1_trough_refuted
        && v5c.a3_edge_supported;

    if !logic_ok {
        return Err(format!(
            "SYN_5 verdict logic control failed: v5a={v5a:?}, v5b={v5b:?}, v5c={v5c:?}"
        ));
    }

    Ok(SyntheticControlReport {
        recomb_planck_fiducial: fid_rec,
        syn1_lcdm_verdict: v1,
        syn1_m0_chi2: c1_sn.m0,
        syn2_cpl_verdict: v2,
        syn2_chi2: c2_sn,
        syn3_m1_verdict: v3,
        syn3_chi2: c3_sn,
        syn4_m0p_verdict: v4,
        syn4_delta_chi2_m0_m0p: dchi2_m0_m0p,
        syn5_logic_matrix_pass: logic_ok,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::fermi_dirac_energy_ratio;

    #[test]
    fn fermi_dirac_neutrino_limits_exact() {
        assert!((fermi_dirac_energy_ratio(0.0) - 1.0).abs() < 1e-14);
        let rad = RadiationNu::standard();
        assert!((rad.w_nu_m0 - 6.449e-4).abs() < 2e-6);
    }

    #[test]
    fn analytical_m_profiling_invariant_under_magnitude_shift() {
        let rad = RadiationNu::standard();
        let nuis = CosmoNuisance {
            omega_m0: 0.30,
            h: 0.68,
            omega_b: 0.0223,
        };
        let bg = FlatBackground::build(nuis, DarkEnergyModel::M0Lambda, rad).expect("bg");
        let (_, _, sn_a) = build_synthetic_mock(
            nuis,
            DarkEnergyModel::M0Lambda,
            rad,
            RecombinationModel::RecfastBdf,
            -19.25,
        )
        .expect("sn_a");
        let (_, _, sn_b) = build_synthetic_mock(
            nuis,
            DarkEnergyModel::M0Lambda,
            rad,
            RecombinationModel::RecfastBdf,
            -17.80,
        )
        .expect("sn_b");
        let (ca, ma) = sn_a.chi2_profiled_m(&bg).expect("ca");
        let (cb, mb) = sn_b.chi2_profiled_m(&bg).expect("cb");
        assert!(ca < 1e-20 && cb < 1e-20);
        assert!((ma - (-19.25)).abs() < 1e-12);
        assert!((mb - (-17.80)).abs() < 1e-12);
    }

    #[test]
    fn inv_cov_matches_cholesky_exact() {
        let rad = RadiationNu::standard();
        let nuis = CosmoNuisance {
            omega_m0: 0.30,
            h: 0.68,
            omega_b: 0.0223,
        };
        let bg = FlatBackground::build(nuis, DarkEnergyModel::M0Lambda, rad).expect("bg");
        let pts = vec![
            SnPoint {
                z_cmb: 0.05,
                z_hel: 0.051,
                m_b: 17.50,
            },
            SnPoint {
                z_cmb: 0.30,
                z_hel: 0.302,
                m_b: 21.70,
            },
            SnPoint {
                z_cmb: 0.80,
                z_hel: 0.801,
                m_b: 24.15,
            },
        ];
        // Simple SPD 3x3 covariance and its exact analytical inverse
        let cov = vec![
            vec![0.04, 0.01, 0.005],
            vec![0.01, 0.05, 0.008],
            vec![0.005, 0.008, 0.06],
        ];
        // Exact cofactor inverse of 3x3 symmetric matrix
        let a = cov[0][0];
        let b = cov[0][1];
        let c = cov[0][2];
        let d = cov[1][1];
        let e = cov[1][2];
        let f = cov[2][2];
        let det = a * (d * f - e * e) - b * (b * f - c * e) + c * (b * e - c * d);
        let inv = vec![
            (d * f - e * e) / det,
            (c * e - b * f) / det,
            (b * e - c * d) / det,
            (c * e - b * f) / det,
            (a * f - c * c) / det,
            (b * c - a * e) / det,
            (b * e - c * d) / det,
            (b * c - a * e) / det,
            (a * d - b * b) / det,
        ];
        let sn_chol = SnLikelihood::new("chol", pts.clone(), &cov).expect("sn_chol");
        let sn_inv = SnLikelihood::from_inv_cov("inv", pts, inv).expect("sn_inv");
        let (c1, m1) = sn_chol.chi2_profiled_m(&bg).expect("c1");
        let (c2, m2) = sn_inv.chi2_profiled_m(&bg).expect("c2");
        assert!((c1 - c2).abs() < 1e-12, "chi2 mismatch: {c1} vs {c2}");
        assert!((m1 - m2).abs() < 1e-12, "m_hat mismatch: {m1} vs {m2}");
    }

    #[test]
    fn all_five_g4_synthetic_controls_pass() {
        let rep = run_synthetic_controls().expect("all 5 G4 synthetic controls must pass");
        assert!(rep.syn1_lcdm_verdict.a5_inconclusive);
        assert!(rep.syn2_cpl_verdict.a2_edge_refuted);
        assert!(!rep.syn2_cpl_verdict.a3_edge_supported);
        assert!(rep.syn3_m1_verdict.a3_edge_supported);
        assert!(!rep.syn3_m1_verdict.a2_edge_refuted);
        assert_ne!(rep.syn4_m0p_verdict.a0p, A0pDiagnostic::None);
        assert!(rep.syn5_logic_matrix_pass);
    }
}
