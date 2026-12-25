//! CLI driver `dsw-g3-solver` built on `rusty-SUNDIALS` CVODE BDF 1–5.
//!
//! Computes all Gate G3 pre-data cosmological prediction tables for
//! `SocrateAI-Scientific-Cosmology-DeSitterWindow` (zero public data downloaded).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use dsw_cosmology_ode::{
    LAM_0, LAM_S, M_RAD_G1_EWALD, OM0_FID, OM0_SENS, Z_INI, Z_NODES, brentq,
    check_m1_future_deceleration_bdf, compute_edge_inflation_bdf, m1_shape, run_all_controls,
    shoot_additive_quadratic_bdf, shoot_multiplicative_bdf,
};

fn fmt_f(v: f64) -> String {
    if !v.is_finite() {
        "null".to_string()
    } else {
        format!("{v:.15e}")
    }
}

fn fmt_opt_f(v: Option<f64>) -> String {
    match v {
        Some(x) => fmt_f(x),
        None => "null".to_string(),
    }
}

fn fmt_vec_f(vs: &[f64]) -> String {
    let parts: Vec<String> = vs.iter().map(|&v| fmt_f(v)).collect();
    format!("[{}]", parts.join(", "))
}

fn main() {
    if let Err(err) = run() {
        eprintln!("ERROR: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let mut selftest_only = false;
    let mut out_dir: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--selftest" => selftest_only = true,
            "--out-dir" => {
                i += 1;
                if i < args.len() {
                    out_dir = Some(PathBuf::from(&args[i]));
                } else {
                    return Err("--out-dir requires a directory path".to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }

    let t0 = Instant::now();
    let ctrl = run_all_controls().map_err(|e| format!("CONTROLS FAILED: {e}"))?;
    let t_ctrl = t0.elapsed().as_secs_f64();
    println!("=== dsw-g3-solver (rusty-SUNDIALS CVODE BDF 1-5) ===");
    println!("Controls (4 positive + 2 negative): ALL PASSED in {t_ctrl:.3} s");
    println!(
        "  POS_1 LCDM max_w_err={:.2e}, max_E_err={:.2e}",
        ctrl.pos1_max_w_err, ctrl.pos1_max_e_err
    );
    println!(
        "  POS_2 CLW Omega_phi={:.9} (err={:.2e}), w_vac={:.9} (err={:.2e})",
        ctrl.pos2_om_phi_clw, ctrl.pos2_err_om_clw, ctrl.pos2_w_vac, ctrl.pos2_err_w_vac
    );
    println!(
        "  POS_3 tol convergence max|w_1e-11 - w_1e-9|={:.2e}",
        ctrl.pos3_tol_convergence_diff
    );
    println!(
        "  POS_4 inflection N_tot_PSR(1e-8)={:.2} vs asymp={:.2} (rel={:.2e})",
        ctrl.pos4_n_tot_psr_1e8, ctrl.pos4_n_asymp_1e8, ctrl.pos4_rel_err
    );
    println!(
        "  NEG_1 wrong_lam_s(0.7) shift_w0={:.4}, N_tot={:.2} (< 50)",
        ctrl.neg1_shift_w0, ctrl.neg1_n_tot_wrong
    );
    println!(
        "  NEG_2 steep cutoff delta=1e-5 N_tot_KG={:.2} (< 50)",
        ctrl.neg2_n_tot_kg_1e5
    );

    if selftest_only {
        return Ok(());
    }

    // 1. M1 11x11 quintessence grid + 4 V2 blind-replay anchors
    let t_m1 = Instant::now();
    let mut m1_rows = Vec::with_capacity(121);
    let mut n_viable = 0usize;
    let mut w_min_all = f64::INFINITY;
    let mut w0_min = f64::INFINITY;
    let mut w0_max = f64::NEG_INFINITY;
    let mut decel_all = true;

    for i_d in 0..11 {
        let l10d = -6.0 + 0.5 * (i_d as f64);
        let delta = 10.0_f64.powf(l10d);
        for i_p in 0..11 {
            let phi_i = ((-0.30 + 0.15 * (i_p as f64)) * 10000.0).round() / 10000.0;
            let sol = shoot_multiplicative_bdf(
                move |p| {
                    let (f, d, _, _) = m1_shape(p, delta, LAM_S);
                    (f, d)
                },
                phi_i,
                OM0_FID,
                1e-11,
                1e-13,
                false,
            );
            let fut = if sol.viable {
                n_viable += 1;
                w_min_all = w_min_all.min(sol.w_min);
                w0_min = w0_min.min(sol.w_0);
                w0_max = w0_max.max(sol.w_0);
                let f = check_m1_future_deceleration_bdf(
                    delta,
                    sol.v0_tilde,
                    sol.phi_0,
                    sol.x_0,
                    OM0_FID,
                );
                if !f.decelerates_in_future {
                    decel_all = false;
                }
                Some(f)
            } else {
                None
            };
            m1_rows.push((delta, l10d, phi_i, sol, fut));
        }
    }

    let anchor_specs = [
        (1e-2_f64, 0.30_f64, OM0_FID),
        (1e-1_f64, 0.00_f64, OM0_FID),
        (1e-4_f64, 0.60_f64, OM0_FID),
        (1e-2_f64, 0.30_f64, OM0_SENS),
    ];
    let mut anchors = Vec::new();
    for &(d_a, p_a, om_a) in &anchor_specs {
        let sol_tight = shoot_multiplicative_bdf(
            move |p| {
                let (f, d, _, _) = m1_shape(p, d_a, LAM_S);
                (f, d)
            },
            p_a,
            om_a,
            1e-11,
            1e-13,
            false,
        );
        let sol_loose = shoot_multiplicative_bdf(
            move |p| {
                let (f, d, _, _) = m1_shape(p, d_a, LAM_S);
                (f, d)
            },
            p_a,
            om_a,
            1e-9,
            1e-11,
            false,
        );
        let diff_tol = sol_tight
            .w_z
            .iter()
            .zip(sol_loose.w_z.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        anchors.push((d_a, p_a, om_a, sol_tight, diff_tol));
    }
    let dt_m1 = t_m1.elapsed().as_secs_f64();

    // 2. M0' (11 curves), P3 heavy control (4 curves), and M_thaw (25 points)
    let t_m0 = Instant::now();
    let m_ref = 3.0_f64.sqrt();
    let mut m0p_curves = Vec::new();
    for i_psi in 0..11 {
        let psi_i = ((0.1 * (i_psi as f64)) * 100.0).round() / 100.0;
        let sol = shoot_additive_quadratic_bdf(m_ref, psi_i, OM0_FID, 1e-11, 1e-13);
        m0p_curves.push((m_ref, psi_i, sol));
    }
    let mut p3_curves = Vec::new();
    for &psi_i in &[0.0_f64, 0.02, 0.05, 0.10] {
        let sol = shoot_additive_quadratic_bdf(M_RAD_G1_EWALD, psi_i, OM0_FID, 1e-10, 1e-12);
        p3_curves.push((M_RAD_G1_EWALD, psi_i, sol));
    }
    let mut mthaw_rows = Vec::new();
    for &k in &[0.5_f64, 1.0, 1.5, 2.0, 2.5] {
        for &frac in &[0.0_f64, 0.15, 0.30, 0.45, 0.60] {
            let psi_i = frac / k;
            let sol = shoot_multiplicative_bdf(
                move |p| {
                    let f = 1.0 - 0.5 * (k * p) * (k * p);
                    if f <= 0.0 {
                        (-1.0, 0.0)
                    } else {
                        (f, -(k * k * p) / f)
                    }
                },
                psi_i,
                OM0_FID,
                1e-10,
                1e-12,
                true,
            );
            mthaw_rows.push((k, frac, psi_i, sol));
        }
    }
    let dt_m0 = t_m0.elapsed().as_secs_f64();

    // 3. Edge inflation (P4, P5): 41-point log scan + delta_crit + iso-n_s contours
    let t_inf = Instant::now();
    let mut scan = Vec::with_capacity(41);
    for i_s in 0..41 {
        let l10d = -7.0 + 0.05 * (i_s as f64);
        let delta = 10.0_f64.powf(l10d);
        let pt = compute_edge_inflation_bdf(delta, &[50, 55, 60], LAM_S, true)
            .map_err(|e| format!("inflation scan point log10_delta={l10d}: {e}"))?;
        scan.push(pt);
    }

    let mut delta_crit = [0.0_f64; 3];
    for (idx, &nt) in [50usize, 55, 60].iter().enumerate() {
        let l_c = brentq(
            |l10d| {
                compute_edge_inflation_bdf(10.0_f64.powf(l10d), &[nt], LAM_S, false)
                    .map(|p| p.n_tot_kg - ((nt as f64) + 2.0))
                    .unwrap_or(f64::NAN)
            },
            -6.5,
            -4.5,
            1e-7,
            1e-7,
            80,
        )
        .map_err(|e| format!("delta_crit bracket failed for N={nt}: {e}"))?;
        delta_crit[idx] = 10.0_f64.powf(l_c);
    }

    let ns_targets = [0.953_f64, 0.9636, 0.9752, 0.984, 1.000];
    #[allow(clippy::type_complexity)]
    let mut iso_ns: Vec<(usize, f64, Option<(f64, f64, f64, f64)>)> = Vec::new();
    for (n_idx, &nt) in [50usize, 55, 60].iter().enumerate() {
        for &ns_t in &ns_targets {
            let mut bracket = None;
            let pts: Vec<(f64, f64)> = scan
                .iter()
                .filter(|p| p.observables[n_idx].status == "ok")
                .map(|p| (p.log10_delta, p.observables[n_idx].ns_kg))
                .collect();
            for win in pts.windows(2) {
                if (win[0].1 - ns_t) * (win[1].1 - ns_t) <= 0.0 {
                    bracket = Some((win[0].0, win[1].0));
                    break;
                }
            }
            let found = if let Some((l1, l2)) = bracket {
                let l_star = brentq(
                    |l10d| {
                        compute_edge_inflation_bdf(10.0_f64.powf(l10d), &[nt], LAM_S, false)
                            .map(|p| p.observables[0].ns_kg - ns_t)
                            .unwrap_or(f64::NAN)
                    },
                    l1,
                    l2,
                    1e-8,
                    1e-8,
                    80,
                )
                .map_err(|e| format!("iso_ns brentq failed for N={nt}, ns={ns_t}: {e}"))?;
                let d_star = 10.0_f64.powf(l_star);
                let pt_star = compute_edge_inflation_bdf(d_star, &[nt], LAM_S, false)
                    .map_err(|e| format!("iso_ns eval failed for N={nt}, delta={d_star:e}: {e}"))?;
                let o = pt_star
                    .observables
                    .first()
                    .ok_or_else(|| format!("missing observable for N={nt}"))?;
                Some((d_star, o.r_kg, o.alpha_s_kg, o.omega_gw_h2[1]))
            } else {
                None
            };
            iso_ns.push((nt, ns_t, found));
        }
    }

    let mut max_r_red = 0.0_f64;
    let mut max_gw_red = 0.0_f64;
    for p in &scan {
        for o in &p.observables {
            if o.status == "ok" && o.ns_kg <= 1.00 {
                max_r_red = max_r_red.max(o.r_kg);
                for &gw in &o.omega_gw_h2 {
                    max_gw_red = max_gw_red.max(gw);
                }
            }
        }
    }
    let dt_inf = t_inf.elapsed().as_secs_f64();
    let total_s = t0.elapsed().as_secs_f64();

    println!(
        "\nM1 Quintessence ({n_viable}/121 viable, {dt_m1:.3} s): w0 in [{w0_min:.6}, {w0_max:.6}], min w(z)={w_min_all:.6}, future decel all={decel_all}"
    );
    for (d_a, p_a, om_a, s, dtol) in &anchors {
        println!(
            "  Anchor d={d_a:.0e}, phi_i={p_a:+.2}, Om0={om_a:.3}: w0={:.8}, w(0.5)={:.8}, w(1.5)={:.8}, V0={:.10}, tol_diff={dtol:.2e}",
            s.w_0, s.w_z[4], s.w_z[9], s.v0_tilde
        );
    }
    let mthaw_ok = mthaw_rows.iter().filter(|r| r.3.viable).count();
    let m0p_last = m0p_curves
        .last()
        .ok_or_else(|| "empty m0p_curves".to_string())?;
    let p3_last = p3_curves
        .last()
        .ok_or_else(|| "empty p3_curves".to_string())?;
    println!(
        "M0'/P3/M_thaw ({dt_m0:.3} s): M0' w0={:.6}..{:.6}, P3 heavy(0.10) w0={:.8}, M_thaw viable={mthaw_ok}/25",
        m0p_curves[0].2.w_0, m0p_last.2.w_0, p3_last.2.w_0
    );
    println!(
        "Edge Inflation ({dt_inf:.3} s): delta_crit N50={:.3e} N55={:.3e} N60={:.3e} | max r(red)={max_r_red:.3e} (<1e-6: {}) | max GW={max_gw_red:.3e} (<1e-20: {})",
        delta_crit[0],
        delta_crit[1],
        delta_crit[2],
        max_r_red < 1e-6,
        max_gw_red < 1e-20
    );
    for &nt in &[50usize, 55, 60] {
        let c1 = iso_ns
            .iter()
            .find(|x| x.0 == nt && (x.1 - 0.9636).abs() < 1e-6)
            .and_then(|x| x.2)
            .ok_or_else(|| format!("missing iso_ns N={nt} ns=0.9636"))?;
        let c2 = iso_ns
            .iter()
            .find(|x| x.0 == nt && (x.1 - 0.9752).abs() < 1e-6)
            .and_then(|x| x.2)
            .ok_or_else(|| format!("missing iso_ns N={nt} ns=0.9752"))?;
        println!(
            "  N={nt}: ns=0.9636 @ delta={:.4e} (r={:.2e}, alpha_s={:+.5}) | ns=0.9752 @ delta={:.4e} (r={:.2e}, alpha_s={:+.5})",
            c1.0, c1.1, c1.2, c2.0, c2.1, c2.2
        );
    }
    println!("Total rusty-SUNDIALS CVODE BDF elapsed: {total_s:.3} s");

    if let Some(dir) = out_dir {
        fs::create_dir_all(&dir).map_err(|e| format!("create_dir_all {}: {e}", dir.display()))?;

        // Deterministic canonical JSONs (no wall-clock elapsed_s so sha256 is bit-for-bit reproducible)
        let ctrl_json = format!(
            "{{\n  \"engine\": \"rusty-SUNDIALS CVODE BDF 1-5 (dsw-cosmology-ode)\",\n  \"controls\": {{\n    \"POS_1_LCDM_limit\": {{\"pass\": true, \"max_w_err\": {}, \"max_E_err\": {}}},\n    \"POS_2_CLW_scaling_attractor\": {{\"pass\": true, \"Omega_phi_CLW\": {}, \"err_Omega_phi_vs_5_8\": {}, \"w_phi_CLW\": {}, \"w_phi_vac\": {}, \"err_w_vac_vs_0_6\": {}}},\n    \"POS_3_cvode_tol_convergence\": {{\"pass\": true, \"w0_rtol_1e11\": {}, \"w0_rtol_1e9\": {}, \"max_diff_w_z\": {}}},\n    \"POS_4_inflection_analytic_limit\": {{\"pass\": true, \"N_tot_PSR_1e-8\": {}, \"N_asymp_1e-8\": {}, \"rel_err\": {}}},\n    \"NEG_1_wrong_normalization_detector\": {{\"pass\": true, \"w0_G1_lam_s_phi0\": {}, \"w0_wrong_lam_s_0_7_phi0\": {}, \"abs_shift_w0\": {}, \"N_tot_KG_wrong_lam_s_1e-6\": {}}},\n    \"NEG_2_steep_inflation_cutoff\": {{\"pass\": true, \"delta\": 1.0e-5, \"N_tot_KG\": {}}}\n  }}\n}}\n",
            fmt_f(ctrl.pos1_max_w_err),
            fmt_f(ctrl.pos1_max_e_err),
            fmt_f(ctrl.pos2_om_phi_clw),
            fmt_f(ctrl.pos2_err_om_clw),
            fmt_f(ctrl.pos2_w_clw),
            fmt_f(ctrl.pos2_w_vac),
            fmt_f(ctrl.pos2_err_w_vac),
            fmt_f(ctrl.pos3_w0_rtol_1e11),
            fmt_f(ctrl.pos3_w0_rtol_1e9),
            fmt_f(ctrl.pos3_tol_convergence_diff),
            fmt_f(ctrl.pos4_n_tot_psr_1e8),
            fmt_f(ctrl.pos4_n_asymp_1e8),
            fmt_f(ctrl.pos4_rel_err),
            fmt_f(ctrl.neg1_w0_g1),
            fmt_f(ctrl.neg1_w0_wrong_07),
            fmt_f(ctrl.neg1_shift_w0),
            fmt_f(ctrl.neg1_n_tot_wrong),
            fmt_f(ctrl.neg2_n_tot_kg_1e5),
        );
        fs::write(dir.join("g3_controls.json"), ctrl_json)
            .map_err(|e| format!("write g3_controls.json: {e}"))?;

        let mut anchor_strs = Vec::new();
        for (d_a, p_a, om_a, s, dtol) in &anchors {
            anchor_strs.push(format!(
                "    {{\n      \"delta\": {}, \"phi_i\": {}, \"Om0\": {}, \"V0_tilde\": {}, \"E0_closure_err\": {}, \"phi_0\": {}, \"w_0\": {}, \"w0_cpl_eff\": {}, \"wa_cpl_eff\": {}, \"cvode_steps\": {}, \"cvode_tol_diff_w\": {},\n      \"w_z\": {},\n      \"E_z\": {}\n    }}",
                fmt_f(*d_a), fmt_f(*p_a), fmt_f(*om_a), fmt_f(s.v0_tilde), fmt_f(s.e0_closure_err),
                fmt_f(s.phi_0), fmt_f(s.w_0), fmt_f(s.w0_cpl_eff), fmt_f(s.wa_cpl_eff),
                s.cvode_steps, fmt_f(*dtol), fmt_vec_f(&s.w_z), fmt_vec_f(&s.e_z),
            ));
        }
        let mut grid_strs = Vec::new();
        for (delta, l10d, phi_i, s, fut) in &m1_rows {
            let fut_s = match fut {
                Some(f) => format!(
                    "{{\"decelerates_in_future\": {}, \"N_decel_crossing\": {}, \"q_at_N0\": {}}}",
                    f.decelerates_in_future,
                    fmt_opt_f(f.n_decel_crossing),
                    fmt_f(f.q_at_n0),
                ),
                None => "{}".to_string(),
            };
            grid_strs.push(format!(
                "    {{\n      \"delta\": {}, \"log10_delta\": {}, \"phi_i\": {}, \"Om0\": {}, \"viable\": {}, \"V0_tilde\": {}, \"E0_closure_err\": {}, \"phi_0\": {}, \"w_0\": {}, \"w_min\": {}, \"w_max\": {}, \"w0_cpl_eff\": {}, \"wa_cpl_eff\": {}, \"cvode_steps\": {},\n      \"future\": {fut_s},\n      \"w_z\": {},\n      \"E_z\": {}\n    }}",
                fmt_f(*delta), fmt_f(*l10d), fmt_f(*phi_i), fmt_f(OM0_FID), s.viable,
                fmt_f(s.v0_tilde), fmt_f(s.e0_closure_err), fmt_f(s.phi_0), fmt_f(s.w_0),
                fmt_f(s.w_min), fmt_f(s.w_max), fmt_f(s.w0_cpl_eff), fmt_f(s.wa_cpl_eff),
                s.cvode_steps, fmt_vec_f(&s.w_z), fmt_vec_f(&s.e_z),
            ));
        }
        let m1_json = format!(
            "{{\n  \"model\": \"M1_canonical_edge_quintessence\",\n  \"engine\": \"rusty-SUNDIALS CVODE BDF 1-5 (rtol=1e-11, atol=1e-13)\",\n  \"normalization_source\": \"G1 verified (PR #3 & PR #4): v^T K v / M_4^2 = 135/2, lam_s = sqrt(2/15)\",\n  \"lam_s\": {},\n  \"lam_0\": {},\n  \"Om0_fiducial\": {},\n  \"z_ini\": {},\n  \"z_nodes\": {},\n  \"prior_box\": {{\"delta_log10_range\": [-6.0, -1.0], \"phi_i_M4_range\": [-0.3, 1.2], \"plateau_motivation\": \"Intrinsic slow-roll plateau eps_V <= 1 at delta -> 0+ is [-0.3012, +1.3286] M_4\"}},\n  \"summary\": {{\"n_points\": 121, \"n_viable\": {n_viable}, \"global_min_w_z\": {}, \"p2_non_phantom_all\": {}, \"p2_future_deceleration_all\": {decel_all}, \"w0_range\": [{}, {}]}},\n  \"v2_replay_anchors\": [\n{}\n  ],\n  \"grid\": [\n{}\n  ]\n}}\n",
            fmt_f(LAM_S),
            fmt_f(LAM_0),
            fmt_f(OM0_FID),
            fmt_f(Z_INI),
            fmt_vec_f(&Z_NODES),
            fmt_f(w_min_all),
            w_min_all >= -1.0 - 1e-12,
            fmt_f(w0_min),
            fmt_f(w0_max),
            anchor_strs.join(",\n"),
            grid_strs.join(",\n"),
        );
        fs::write(dir.join("m1_quintessence_grid.json"), m1_json)
            .map_err(|e| format!("write m1_quintessence_grid.json: {e}"))?;

        let fmt_quad = |rows: &[(f64, f64, dsw_cosmology_ode::ScalarSolution)]| -> String {
            let parts: Vec<String> = rows
                .iter()
                .map(|(m, psi, s)| {
                    format!(
                        "      {{\"m_over_H0\": {}, \"psi_i\": {}, \"viable\": {}, \"V0_tilde\": {}, \"w_0\": {}, \"w_min\": {}, \"w_max\": {}, \"cvode_steps\": {}, \"w_z\": {}, \"E_z\": {}}}",
                        fmt_f(*m), fmt_f(*psi), s.viable, fmt_f(s.v0_tilde), fmt_f(s.w_0),
                        fmt_f(s.w_min), fmt_f(s.w_max), s.cvode_steps, fmt_vec_f(&s.w_z), fmt_vec_f(&s.e_z),
                    )
                })
                .collect();
            parts.join(",\n")
        };
        let mthaw_strs: Vec<String> = mthaw_rows
            .iter()
            .map(|(k, frac, psi, s)| {
                format!(
                    "      {{\"k\": {}, \"psi_i_times_k\": {}, \"psi_i\": {}, \"viable\": {}, \"reason\": \"{}\", \"V0_tilde\": {}, \"w_0\": {}, \"w_min\": {}, \"w_max\": {}, \"w0_cpl_eff\": {}, \"wa_cpl_eff\": {}, \"cvode_steps\": {}, \"w_z\": {}, \"E_z\": {}}}",
                    fmt_f(*k), fmt_f(*frac), fmt_f(*psi), s.viable, s.reason, fmt_f(s.v0_tilde),
                    fmt_f(s.w_0), fmt_f(s.w_min), fmt_f(s.w_max), fmt_f(s.w0_cpl_eff),
                    fmt_f(s.wa_cpl_eff), s.cvode_steps, fmt_vec_f(&s.w_z), fmt_vec_f(&s.e_z),
                )
            })
            .collect();
        let m0_json = format!(
            "{{\n  \"engine\": \"rusty-SUNDIALS CVODE BDF 1-5\",\n  \"Om0_fiducial\": {},\n  \"z_ini\": {},\n  \"z_nodes\": {},\n  \"M0p\": {{\n    \"definition\": \"V(psi) = V_0 + (1/2) m_ref^2 psi^2 with m_ref = sqrt(3) H_0; 1 free parameter psi_i in [0, 1.0] M_4\",\n    \"curves\": [\n{}\n    ]\n  }},\n  \"P3_heavy_trough_control\": {{\n    \"definition\": \"Same quadratic trough at G1/PR#4 exact Ewald mass m_rad/H = 12.516866\",\n    \"curves\": [\n{}\n    ]\n  }},\n  \"M_thaw\": {{\n    \"definition\": \"V(psi) = V_0 * (1 - (1/2) k^2 psi^2), 2 free parameters k in [0.1, 3.0], psi_i in [0, 0.95/k)\",\n    \"n_viable\": {mthaw_ok},\n    \"grid\": [\n{}\n    ]\n  }}\n}}\n",
            fmt_f(OM0_FID),
            fmt_f(Z_INI),
            fmt_vec_f(&Z_NODES),
            fmt_quad(&m0p_curves),
            fmt_quad(&p3_curves),
            mthaw_strs.join(",\n"),
        );
        fs::write(dir.join("m0p_and_mthaw_reference.json"), m0_json)
            .map_err(|e| format!("write m0p_and_mthaw_reference.json: {e}"))?;

        let mut iso_blocks = Vec::new();
        for &nt in &[50usize, 55, 60] {
            let mut entries = Vec::new();
            for &ns_t in &ns_targets {
                let rec = iso_ns
                    .iter()
                    .find(|x| x.0 == nt && (x.1 - ns_t).abs() < 1e-6)
                    .ok_or_else(|| format!("missing iso_ns entry N={nt} ns={ns_t}"))?;
                let val_s = match rec.2 {
                    Some((d, r, a_s, gw10)) => format!(
                        "{{\"delta\": {}, \"r_KG\": {}, \"alpha_s_KG\": {}, \"Omega_GW_h2_10nHz\": {}}}",
                        fmt_f(d),
                        fmt_f(r),
                        fmt_f(a_s),
                        fmt_f(gw10),
                    ),
                    None => "null".to_string(),
                };
                entries.push(format!("      \"ns_{ns_t:.4}\": {val_s}"));
            }
            iso_blocks.push(format!(
                "    \"N{nt}\": {{\n{}\n    }}",
                entries.join(",\n")
            ));
        }
        let mut scan_strs = Vec::new();
        for p in &scan {
            let mut obs_entries = Vec::new();
            for o in &p.observables {
                if o.status != "ok" {
                    obs_entries.push(format!(
                        "        \"N{}\": {{\"status\": \"{}\", \"N_tot_KG\": {}}}",
                        o.n_target,
                        o.status,
                        fmt_f(p.n_tot_kg),
                    ));
                } else {
                    obs_entries.push(format!(
                        "        \"N{}\": {{\"status\": \"ok\", \"phi_N\": {}, \"eps1\": {}, \"eps2\": {}, \"ns_KG\": {}, \"r_KG\": {}, \"alpha_s_KG\": {}, \"ns_PSR_at_phiN\": {}, \"r_PSR_at_phiN\": {}, \"alpha_s_PSR_at_phiN\": {}, \"phi_N_pure_PSR\": {}, \"ns_pure_PSR\": {}, \"r_pure_PSR\": {}, \"alpha_s_pure_PSR\": {}, \"Omega_GW_h2\": {{\"1nHz\": {}, \"10nHz\": {}, \"100nHz\": {}}}}}",
                        o.n_target, fmt_f(o.phi_n), fmt_f(o.eps1), fmt_f(o.eps2),
                        fmt_f(o.ns_kg), fmt_f(o.r_kg), fmt_f(o.alpha_s_kg),
                        fmt_f(o.ns_psr_at_phin), fmt_f(o.r_psr_at_phin), fmt_f(o.alpha_s_psr_at_phin),
                        fmt_opt_f(o.phi_n_pure_psr), fmt_opt_f(o.ns_pure_psr), fmt_opt_f(o.r_pure_psr),
                        fmt_opt_f(o.alpha_s_pure_psr),
                        fmt_f(o.omega_gw_h2[0]), fmt_f(o.omega_gw_h2[1]), fmt_f(o.omega_gw_h2[2]),
                    ));
                }
            }
            scan_strs.push(format!(
                "    {{\n      \"delta\": {}, \"log10_delta\": {}, \"phi_left_sr\": {}, \"phi_end_sr\": {}, \"phi_end_kg\": {}, \"N_tot_PSR\": {}, \"N_tot_KG\": {},\n      \"observables\": {{\n{}\n      }}\n    }}",
                fmt_f(p.delta), fmt_f(p.log10_delta), fmt_opt_f(p.phi_left_sr), fmt_opt_f(p.phi_end_sr),
                fmt_f(p.phi_end_kg), fmt_opt_f(p.n_tot_psr), fmt_f(p.n_tot_kg), obs_entries.join(",\n"),
            ));
        }
        let inf_json = format!(
            "{{\n  \"model\": \"M1_edge_inflection_inflation\",\n  \"engine\": \"rusty-SUNDIALS CVODE BDF 1-5 (rtol=1e-11, atol=1e-13)\",\n  \"normalization_source\": \"G1 verified (PR #3 & PR #4): lam_s = sqrt(2/15)\",\n  \"delta_range\": [1.0e-7, 1.0e-5],\n  \"N_targets\": [50, 55, 60],\n  \"delta_crit_insufficient_efolds\": {{\"N50\": {}, \"N55\": {}, \"N60\": {}}},\n  \"summary_P4_P5\": {{\"max_r_over_all_red_tilted_points\": {}, \"P4_r_lt_1e-6_holds_all_red_tilted\": {}, \"max_Omega_GW_h2_nHz_over_red_tilted\": {}, \"P5_Omega_GW_h2_lt_1e-20_holds_all_red_tilted\": {}}},\n  \"iso_ns_theoretical_contours\": {{\n{}\n  }},\n  \"scan\": [\n{}\n  ]\n}}\n",
            fmt_f(delta_crit[0]),
            fmt_f(delta_crit[1]),
            fmt_f(delta_crit[2]),
            fmt_f(max_r_red),
            max_r_red < 1e-6,
            fmt_f(max_gw_red),
            max_gw_red < 1e-20,
            iso_blocks.join(",\n"),
            scan_strs.join(",\n"),
        );
        fs::write(dir.join("edge_inflation_p4_p5.json"), inf_json)
            .map_err(|e| format!("write edge_inflation_p4_p5.json: {e}"))?;
        println!(
            "Wrote 4 deterministic hashed JSON files to {}",
            dir.display()
        );
    }
    Ok(())
}
