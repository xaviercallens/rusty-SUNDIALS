//! CLI runner `dsw-g4-selftest`: executes all 5 pre-measurement G4 synthetic controls
//! (zero public observational data read or downloaded).

#![forbid(unsafe_code)]

use std::time::Instant;

use dsw_g4_likelihood::run_synthetic_controls;

fn main() {
    if let Err(err) = run() {
        eprintln!("G4 SYNTHETIC CONTROLS FAILED: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let t0 = Instant::now();
    let rep = run_synthetic_controls()?;
    let dt = t0.elapsed().as_secs_f64();

    println!("=== dsw-g4-selftest (rusty-SUNDIALS CVODE BDF 1-5, ZERO public data) ===");
    println!(
        "  [PASS] REC_0  RecfastBdf Planck-fiducial: z*={:.3}, r*={:.3} Mpc, D_M={:.2} Mpc, 100*theta*={:.6}, z_d={:.3}, r_d={:.3} Mpc",
        rep.recomb_planck_fiducial.z_star,
        rep.recomb_planck_fiducial.r_star_mpc,
        rep.recomb_planck_fiducial.dm_star_mpc,
        100.0 * rep.recomb_planck_fiducial.theta_star,
        rep.recomb_planck_fiducial.z_drag,
        rep.recomb_planck_fiducial.r_d_mpc,
    );
    println!(
        "  [PASS] SYN_1  Noiseless LCDM mock   -> verdict={} (chi2_M0={:.2e})",
        rep.syn1_lcdm_verdict.primary_label(),
        rep.syn1_m0_chi2,
    );
    println!(
        "  [PASS] SYN_2  Phantom CPL mock      -> verdict={} (chi2: M0={:.2}, M1={:.2}, CPL={:.2e}; A2 excludes A3={})",
        rep.syn2_cpl_verdict.primary_label(),
        rep.syn2_chi2.m0,
        rep.syn2_chi2.m1,
        rep.syn2_chi2.cpl,
        !rep.syn2_cpl_verdict.a3_edge_supported,
    );
    println!(
        "  [PASS] SYN_3  M1 edge mock          -> verdict={} (chi2: M0={:.2}, M1={:.2e}, M_thaw={:.2}, CPL={:.2e})",
        rep.syn3_m1_verdict.primary_label(),
        rep.syn3_chi2.m0,
        rep.syn3_chi2.m1,
        rep.syn3_chi2.m_thaw,
        rep.syn3_chi2.cpl,
    );
    println!(
        "  [PASS] SYN_4  M0' trough mock       -> A0'={:?} (dchi2[M0-M0']={:.2})",
        rep.syn4_m0p_verdict.a0p,
        rep.syn4_delta_chi2_m0_m0p,
    );
    println!(
        "  [PASS] SYN_5  Volet A logic matrix  -> pass={} (3-catalog unanimity + A2 exclusion + no-SN gate)",
        rep.syn5_logic_matrix_pass,
    );
    println!("ALL G4 PRE-DATA SYNTHETIC CONTROLS PASSED in {dt:.3} s");
    Ok(())
}
