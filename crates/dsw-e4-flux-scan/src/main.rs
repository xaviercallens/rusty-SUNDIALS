//! CLI binary `dsw-e4-scan` for Gate G5 (E4) integer flux-scan pre-scan controls
//! and (only upon owner written `GO G5`) pre-registered exploratory flux scans.
//!
//! Strictly `#![forbid(unsafe_code)]`, zero `unwrap()`/`expect()`/`panic!()`.

#![forbid(unsafe_code)]

use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::process::ExitCode;

use dsw_e4_flux_scan::potential::{E4_EPS_THRESHOLD, FluxIntegers};
use dsw_e4_flux_scan::run_prescan_controls;
use dsw_e4_flux_scan::solver::{VacuumStatus, find_vacuum};
use rayon::prelude::*;

fn print_usage() {
    eprintln!(
        "Usage:\n  dsw-e4-scan selftest\n  dsw-e4-scan scan --tuples <FILE> --output <JSON_OUT> [--split 1.7] [--exp-cut 65.0]"
    );
}

fn cmd_selftest() -> ExitCode {
    let outcomes = run_prescan_controls();
    let mut passed = 0usize;
    for c in &outcomes {
        let tag = if c.passed { "PASS" } else { "FAIL" };
        println!("  [{tag}] {}: {}", c.id, c.detail);
        if c.passed {
            passed += 1;
        }
    }
    println!(
        "\ndsw-e4-scan selftest summary: {passed}/{} passed (2 positive + 2 negative controls; ZERO E4 scan executed)",
        outcomes.len()
    );
    if passed == outcomes.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn parse_tuples_file(path: &str) -> Result<Vec<FluxIntegers>, String> {
    let fh = File::open(path).map_err(|e| format!("Cannot open tuples file {path}: {e}"))?;
    let reader = BufReader::new(fh);
    let mut out = Vec::new();
    for (idx, line_res) in reader.lines().enumerate() {
        let line = line_res.map_err(|e| format!("Read error at line {}: {e}", idx + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() != 6 {
            return Err(format!(
                "Line {}: expected 6 integers (k1 k2 kp1 kp2 k_g k3), got {}",
                idx + 1,
                cols.len()
            ));
        }
        let mut vals = [0_i64; 6];
        for i in 0..6 {
            vals[i] = cols[i]
                .parse::<i64>()
                .map_err(|e| format!("Line {} col {}: invalid integer: {e}", idx + 1, i + 1))?;
        }
        out.push(FluxIntegers {
            k1: vals[0],
            k2: vals[1],
            kp1: vals[2],
            kp2: vals[3],
            k_g: vals[4],
            k3: vals[5],
        });
    }
    Ok(out)
}

fn cmd_scan(args: &[String]) -> ExitCode {
    let mut tuples_path: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut split = std::f64::consts::PI;
    let mut exp_cut = 48.0_f64;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--tuples" if i + 1 < args.len() => {
                tuples_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--output" if i + 1 < args.len() => {
                out_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--split" if i + 1 < args.len() => {
                match args[i + 1].parse::<f64>() {
                    Ok(v) if v > 0.0 => split = v,
                    _ => {
                        eprintln!("Invalid --split value");
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            "--exp-cut" if i + 1 < args.len() => {
                match args[i + 1].parse::<f64>() {
                    Ok(v) if v >= 30.0 => exp_cut = v,
                    _ => {
                        eprintln!("Invalid --exp-cut value");
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                print_usage();
                return ExitCode::from(2);
            }
        }
    }

    let (Some(tp), Some(op)) = (tuples_path, out_path) else {
        print_usage();
        return ExitCode::from(2);
    };

    let tuples = match parse_tuples_file(&tp) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return ExitCode::FAILURE;
        }
    };

    // Group tuples by (k1, k2, kp1, kp2, k3) and run deterministic continuation in k_g
    // across parallel flux families via rayon.
    use std::collections::BTreeMap;
    let mut families: BTreeMap<(i64, i64, i64, i64, i64), Vec<FluxIntegers>> = BTreeMap::new();
    for t in tuples {
        families
            .entry((t.k1, t.k2, t.kp1, t.kp2, t.k3))
            .or_default()
            .push(t);
    }
    #[allow(clippy::type_complexity)]
    let fam_vec: Vec<((i64, i64, i64, i64, i64), Vec<FluxIntegers>)> =
        families.into_iter().collect();

    let results_by_fam: Vec<Vec<(FluxIntegers, VacuumStatus)>> = fam_vec
        .into_par_iter()
        .map(|(_key, mut members)| {
            // Sort by distance from witness k_g = 9996 for smooth continuation
            members.sort_by_key(|m| (m.k_g - 9_996).abs());
            let mut seed_pos = [0.0_f64; 10];
            let mut seed_neg = [0.0_f64; 10];
            let mut has_pos = false;
            let mut has_neg = false;
            let mut fam_out = Vec::with_capacity(members.len());

            for m in members {
                let ef = m.effective();
                let seed = if m.k_g >= 9_996 && has_pos {
                    seed_pos
                } else if m.k_g < 9_996 && has_neg {
                    seed_neg
                } else {
                    [0.0; 10]
                };
                let mut status = find_vacuum(ef, seed, split, exp_cut);
                if matches!(status, VacuumStatus::NotMinimum { .. }) && seed != [0.0; 10] {
                    status = find_vacuum(ef, [0.0; 10], split, exp_cut);
                }
                match &status {
                    VacuumStatus::DeSitter(s) | VacuumStatus::AdS(s) => {
                        if m.k_g >= 9_996 {
                            seed_pos = s.x;
                            has_pos = true;
                        } else {
                            seed_neg = s.x;
                            has_neg = true;
                        }
                    }
                    VacuumStatus::NotMinimum { .. } => {}
                }
                fam_out.push((m, status));
            }
            fam_out.sort_by_key(|(m, _)| (m.k1, m.k2, m.kp1, m.kp2, m.k3, m.k_g));
            fam_out
        })
        .collect();

    let mut flat: Vec<(FluxIntegers, VacuumStatus)> =
        results_by_fam.into_iter().flatten().collect();
    flat.sort_by_key(|(m, _)| (m.k1, m.k2, m.kp1, m.kp2, m.k3, m.k_g));

    let total = flat.len();
    let mut n_ds = 0usize;
    let mut n_ads = 0usize;
    let mut n_none = 0usize;
    let mut n_eps_lt = 0usize;
    let mut n_eps_mid_lt = 0usize;

    for (_, st) in &flat {
        match st {
            VacuumStatus::DeSitter(s) => {
                n_ds += 1;
                if s.radial.eps_below_1_98 {
                    n_eps_lt += 1;
                }
                if s.radial.eps_mid_below_1_98 {
                    n_eps_mid_lt += 1;
                }
            }
            VacuumStatus::AdS(_) => n_ads += 1,
            VacuumStatus::NotMinimum { .. } => n_none += 1,
        }
    }

    let frac_eps = if n_ds > 0 {
        n_eps_lt as f64 / n_ds as f64
    } else {
        0.0
    };
    let frac_eps_mid = if n_ds > 0 {
        n_eps_mid_lt as f64 / n_ds as f64
    } else {
        0.0
    };

    let mut out_file = match File::create(&op) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Cannot create output file {op}: {e}");
            return ExitCode::FAILURE;
        }
    };

    let write_res = (|| -> std::io::Result<()> {
        writeln!(out_file, "{{")?;
        writeln!(out_file, "  \"schema_version\": \"dsw-e4-scan-v1\",")?;
        writeln!(out_file, "  \"ewald_split\": {split:.6},")?;
        writeln!(out_file, "  \"ewald_exp_cut\": {exp_cut:.3},")?;
        writeln!(out_file, "  \"eps_threshold\": {:.15},", E4_EPS_THRESHOLD)?;
        writeln!(out_file, "  \"summary\": {{")?;
        writeln!(out_file, "    \"total_tuples\": {total},")?;
        writeln!(out_file, "    \"n_desitter\": {n_ds},")?;
        writeln!(out_file, "    \"n_ads\": {n_ads},")?;
        writeln!(out_file, "    \"n_not_minimum\": {n_none},")?;
        writeln!(out_file, "    \"n_ds_eps_lt_1_98\": {n_eps_lt},")?;
        writeln!(out_file, "    \"fraction_eps_lt_1_98\": {frac_eps:.8},")?;
        writeln!(out_file, "    \"n_ds_eps_mid_lt_1_98\": {n_eps_mid_lt},")?;
        writeln!(
            out_file,
            "    \"fraction_eps_mid_lt_1_98\": {frac_eps_mid:.8}"
        )?;
        writeln!(out_file, "  }},")?;
        writeln!(out_file, "  \"vacua\": [")?;
        let mut first = true;
        for (m, st) in &flat {
            if let VacuumStatus::DeSitter(s) = st {
                let ef = m.effective();
                if !first {
                    writeln!(out_file, ",")?;
                }
                first = false;
                write!(
                    out_file,
                    "    {{\"k\": [{}, {}, {}, {}, {}, {}], \"g\": {}, \"g_eff\": {}, \"n1_thirds\": {}, \"n2_thirds\": {}, \"A\": {:.12e}, \"B\": {:.12e}, \"C\": {:.12e}, \"AC_over_B2\": {:.10}, \"eps\": {:.10}, \"AC_over_B2_zero_shear\": {:.10}, \"eps_zero_shear\": {:.10}, \"eps_lt_1_98\": {}, \"V_dref\": {:.10e}, \"H_min\": {:.6e}, \"grad_inf\": {:.3e}}}",
                    m.k1,
                    m.k2,
                    m.kp1,
                    m.kp2,
                    m.k_g,
                    m.k3,
                    ef.g,
                    ef.g_eff,
                    ef.n1_thirds,
                    ef.n2_thirds,
                    s.radial.a_with_shear,
                    s.radial.b_with_shear,
                    s.radial.c_with_shear,
                    s.radial.ratio_with_shear,
                    s.radial.eps_with_shear,
                    s.radial.ratio_zero_shear,
                    s.radial.eps_zero_shear,
                    s.radial.eps_below_1_98,
                    s.energy_dref,
                    s.hess_min_eig,
                    s.grad_inf
                )?;
            }
        }
        writeln!(out_file)?;
        writeln!(out_file, "  ]")?;
        writeln!(out_file, "}}")?;
        Ok(())
    })();

    if let Err(e) = write_res {
        eprintln!("Write error: {e}");
        return ExitCode::FAILURE;
    }

    println!(
        "E4 scan complete: total={total}, dS={n_ds}, AdS={n_ads}, none={n_none}, frac(eps<1/98)={frac_eps:.6} ({n_eps_lt}/{n_ds})"
    );
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return ExitCode::from(2);
    }
    match args[1].as_str() {
        "selftest" => cmd_selftest(),
        "scan" => cmd_scan(&args[2..]),
        _ => {
            print_usage();
            ExitCode::from(2)
        }
    }
}
