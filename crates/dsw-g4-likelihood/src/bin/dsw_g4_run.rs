#![forbid(unsafe_code)]
//! Deterministic CLI driver for `dsw-g4-likelihood` (Gate G4 Volet A evaluation,
//! real-covariance synthetic controls, and 5-model profiled-chi^2 fits).
//!
//! Zero observational data are embedded in this binary; all datasets are passed explicitly
//! via CLI paths. Zero `unwrap()`, `expect()`, or `panic!`.

use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use dsw_g4_likelihood::background::{CosmoNuisance, DarkEnergyModel, FlatBackground, RadiationNu};
use dsw_g4_likelihood::likelihood::{
    BaoLikelihood, CmbCompressedPrior, CmbThirdParam, CombinedLikelihood, SnLikelihood, SnPoint,
};
use dsw_g4_likelihood::optimize::{ModelFamily, ProfileFitResult, profile_fit};
use dsw_g4_likelihood::recombination::{RecombinationModel, solve_recombination};
use dsw_g4_likelihood::verdict::{A0pDiagnostic, ModelChi2Set, VoletAVerdict};
use qf_bao_distances::{BaoPoint, BaoQuantity};

struct SnSpec {
    name: String,
    pts_path: String,
    mat_path: String,
    is_invcov: bool,
}

struct CliConfig {
    mode: String,
    bao_mean: Option<String>,
    bao_cov: Option<String>,
    cmb_path: Option<String>,
    sn_specs: Vec<SnSpec>,
    dz_star: f64,
    dz_drag: f64,
    max_iter: usize,
    points_path: Option<String>,
    truth_spec: Option<String>,
    output_path: Option<String>,
}

fn parse_f64(s: &str, ctx: &str) -> Result<f64, String> {
    s.trim()
        .parse::<f64>()
        .map_err(|e| format!("failed to parse float for {ctx} ('{s}'): {e}"))
}

fn parse_args() -> Result<CliConfig, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        return Err(
            "usage: dsw-g4-run <eval|fit|real-cov-control> [--bao-mean P --bao-cov P] [--cmb P] [--sn name:pts:mat:cov|invcov]... [--dz-star X --dz-drag X] [--max-iter N] [--points P] [--truth H0,ombh2,omch2,model] [--output P]"
                .into(),
        );
    }
    let mode = args[0].clone();
    let mut cfg = CliConfig {
        mode,
        bao_mean: None,
        bao_cov: None,
        cmb_path: None,
        sn_specs: Vec::new(),
        dz_star: 0.0,
        dz_drag: 0.0,
        max_iter: 160,
        points_path: None,
        truth_spec: None,
        output_path: None,
    };
    let mut i = 1usize;
    while i < args.len() {
        let flag = args[i].as_str();
        let next_val = |idx: usize| -> Result<String, String> {
            args.get(idx + 1)
                .cloned()
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        match flag {
            "--bao-mean" => {
                cfg.bao_mean = Some(next_val(i)?);
                i += 2;
            }
            "--bao-cov" => {
                cfg.bao_cov = Some(next_val(i)?);
                i += 2;
            }
            "--cmb" => {
                cfg.cmb_path = Some(next_val(i)?);
                i += 2;
            }
            "--sn" => {
                let raw = next_val(i)?;
                let parts: Vec<&str> = raw.splitn(4, ':').collect();
                if parts.len() != 4 {
                    return Err(format!(
                        "--sn expects name:pts_path:mat_path:cov|invcov, got '{raw}'"
                    ));
                }
                let is_invcov = match parts[3] {
                    "cov" => false,
                    "invcov" => true,
                    other => {
                        return Err(format!(
                            "--sn mode must be 'cov' or 'invcov', got '{other}'"
                        ));
                    }
                };
                cfg.sn_specs.push(SnSpec {
                    name: parts[0].to_string(),
                    pts_path: parts[1].to_string(),
                    mat_path: parts[2].to_string(),
                    is_invcov,
                });
                i += 2;
            }
            "--dz-star" => {
                cfg.dz_star = parse_f64(&next_val(i)?, "--dz-star")?;
                i += 2;
            }
            "--dz-drag" => {
                cfg.dz_drag = parse_f64(&next_val(i)?, "--dz-drag")?;
                i += 2;
            }
            "--max-iter" => {
                let raw = next_val(i)?;
                cfg.max_iter = raw
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --max-iter '{raw}': {e}"))?;
                i += 2;
            }
            "--points" => {
                cfg.points_path = Some(next_val(i)?);
                i += 2;
            }
            "--truth" => {
                cfg.truth_spec = Some(next_val(i)?);
                i += 2;
            }
            "--output" => {
                cfg.output_path = Some(next_val(i)?);
                i += 2;
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    Ok(cfg)
}

fn load_bao(mean_path: &str, cov_path: &str) -> Result<BaoLikelihood, String> {
    let mean_txt =
        fs::read_to_string(mean_path).map_err(|e| format!("read BAO mean '{mean_path}': {e}"))?;
    let mut points = Vec::new();
    for (ln, line) in mean_txt.lines().enumerate() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = s.split_whitespace().collect();
        if cols.len() < 3 {
            return Err(format!("BAO mean line {} has < 3 cols", ln + 1));
        }
        let z = parse_f64(cols[0], "BAO z")?;
        let val = parse_f64(cols[1], "BAO val")?;
        let quantity = match cols[2] {
            "DM_over_rs" => BaoQuantity::DmOverRd,
            "DH_over_rs" => BaoQuantity::DhOverRd,
            "DV_over_rs" => BaoQuantity::DvOverRd,
            q => return Err(format!("unknown BAO quantity '{q}' on line {}", ln + 1)),
        };
        points.push(BaoPoint {
            z,
            value: val,
            quantity,
        });
    }
    let n = points.len();
    let cov_txt =
        fs::read_to_string(cov_path).map_err(|e| format!("read BAO cov '{cov_path}': {e}"))?;
    let mut flat = Vec::with_capacity(n * n);
    for line in cov_txt.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        for tok in s.split_whitespace() {
            flat.push(parse_f64(tok, "BAO cov")?);
        }
    }
    if flat.len() != n * n {
        return Err(format!("BAO cov count ({}) != n*n ({})", flat.len(), n * n));
    }
    let mut cov = Vec::with_capacity(n);
    for i in 0..n {
        cov.push(flat[i * n..(i + 1) * n].to_vec());
    }
    BaoLikelihood::new(points, &cov)
}

fn load_cmb(path: &str) -> Result<CmbCompressedPrior, String> {
    let txt = fs::read_to_string(path).map_err(|e| format!("read CMB '{path}': {e}"))?;
    let lines: Vec<&str> = txt
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    if lines.len() != 5 {
        return Err(format!(
            "CMB file '{path}' must have 5 non-comment lines (mode, mean, 3 cov rows), got {}",
            lines.len()
        ));
    }
    let third_param = match lines[0] {
        "wbc" => CmbThirdParam::Wbc,
        "wm" => CmbThirdParam::Wm,
        other => return Err(format!("CMB mode must be 'wbc' or 'wm', got '{other}'")),
    };
    let parse_vec3 = |line: &str, label: &str| -> Result<[f64; 3], String> {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() != 3 {
            return Err(format!("CMB {label} needs 3 floats, got {}", toks.len()));
        }
        Ok([
            parse_f64(toks[0], label)?,
            parse_f64(toks[1], label)?,
            parse_f64(toks[2], label)?,
        ])
    };
    let mean = parse_vec3(lines[1], "mean")?;
    let cov = [
        parse_vec3(lines[2], "cov[0]")?,
        parse_vec3(lines[3], "cov[1]")?,
        parse_vec3(lines[4], "cov[2]")?,
    ];
    CmbCompressedPrior::new_with_mode(mean, cov, third_param)
}

fn load_sn(spec: &SnSpec) -> Result<SnLikelihood, String> {
    let txt = fs::read_to_string(&spec.pts_path)
        .map_err(|e| format!("read SN pts '{}': {e}", spec.pts_path))?;
    let mut pts = Vec::new();
    for (ln, line) in txt.lines().enumerate() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = s.split_whitespace().collect();
        if toks.len() < 3 {
            return Err(format!("SN line {} has < 3 cols", ln + 1));
        }
        pts.push(SnPoint {
            z_cmb: parse_f64(toks[0], "SN z_cmb")?,
            z_hel: parse_f64(toks[1], "SN z_hel")?,
            m_b: parse_f64(toks[2], "SN m_b")?,
        });
    }
    let n = pts.len();
    let bytes =
        fs::read(&spec.mat_path).map_err(|e| format!("read SN mat '{}': {e}", spec.mat_path))?;
    let expected_bytes = n * n * 8;
    if bytes.len() != expected_bytes {
        return Err(format!(
            "SN mat '{}' has {} bytes, expected {} ({}x{} f64 LE)",
            spec.mat_path,
            bytes.len(),
            expected_bytes,
            n,
            n
        ));
    }
    let mut flat = Vec::with_capacity(n * n);
    #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
    for chunk in bytes.chunks_exact(8) {
        let arr: [u8; 8] = chunk
            .try_into()
            .map_err(|_| "chunk conversion error".to_string())?;
        flat.push(f64::from_le_bytes(arr));
    }
    if spec.is_invcov {
        SnLikelihood::from_inv_cov(spec.name.clone(), pts, flat)
    } else {
        let mut cov = Vec::with_capacity(n);
        for i in 0..n {
            cov.push(flat[i * n..(i + 1) * n].to_vec());
        }
        SnLikelihood::new(spec.name.clone(), pts, &cov)
    }
}

fn parse_model_spec(spec: &str) -> Result<DarkEnergyModel, String> {
    if spec == "m0" {
        return Ok(DarkEnergyModel::M0Lambda);
    }
    let Some((tag, rest)) = spec.split_once(':') else {
        return Err(format!("invalid model spec '{spec}'"));
    };
    match tag {
        "m0p" => Ok(DarkEnergyModel::M0pTrough {
            psi_i: parse_f64(rest, "m0p psi_i")?,
        }),
        "m1" => {
            let (a, b) = rest
                .split_once(',')
                .ok_or_else(|| format!("m1 expects log10_delta,phi_i, got '{rest}'"))?;
            Ok(DarkEnergyModel::M1Edge {
                log10_delta: parse_f64(a, "m1 log10_delta")?,
                phi_i: parse_f64(b, "m1 phi_i")?,
            })
        }
        "mthaw" => {
            let (a, b) = rest
                .split_once(',')
                .ok_or_else(|| format!("mthaw expects k,psi_i_k, got '{rest}'"))?;
            Ok(DarkEnergyModel::MThawHilltop {
                k: parse_f64(a, "mthaw k")?,
                psi_i_k: parse_f64(b, "mthaw psi_i_k")?,
            })
        }
        "cpl" => {
            let (a, b) = rest
                .split_once(',')
                .ok_or_else(|| format!("cpl expects w0,wa, got '{rest}'"))?;
            Ok(DarkEnergyModel::Cpl {
                w0: parse_f64(a, "cpl w0")?,
                wa: parse_f64(b, "cpl wa")?,
            })
        }
        other => Err(format!("unknown model tag '{other}'")),
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

fn format_model_params_json(model: DarkEnergyModel) -> String {
    match model {
        DarkEnergyModel::M0Lambda => "{}".to_string(),
        DarkEnergyModel::M0pTrough { psi_i } => format!("{{\"psi_i\": {psi_i:.12}}}"),
        DarkEnergyModel::M1Edge { log10_delta, phi_i } => format!(
            "{{\"log10_delta\": {log10_delta:.12}, \"delta\": {:.12e}, \"phi_i\": {phi_i:.12}}}",
            10.0_f64.powf(log10_delta)
        ),
        DarkEnergyModel::MThawHilltop { k, psi_i_k } => format!(
            "{{\"k\": {k:.12}, \"psi_i_k\": {psi_i_k:.12}, \"psi_i\": {:.12}}}",
            psi_i_k / k
        ),
        DarkEnergyModel::Cpl { w0, wa } => format!("{{\"w0\": {w0:.12}, \"wa\": {wa:.12}}}"),
    }
}

fn format_fit_json(res: &ProfileFitResult, rad: RadiationNu) -> String {
    let b = res.breakdown;
    let r = b.recomb;
    let h = res.nuisance.h;
    let h0 = 100.0 * h;
    let wbc = res.nuisance.omega_m0 * h * h - rad.w_nu_m0;
    let omch2 = wbc - res.nuisance.omega_b;
    let m_hat_str = match b.m_hat {
        Some(v) => format!("{v:.10}"),
        None => "null".to_string(),
    };
    format!(
        "{{\"family\": \"{}\", \"chi2_total\": {:.10}, \"chi2_bao\": {:.10}, \"chi2_cmb\": {:.10}, \"chi2_sn\": {:.10}, \"m_hat\": {}, \"evals\": {}, \"H0\": {:.10}, \"omega_m0\": {:.10}, \"omega_b\": {:.10}, \"omega_c\": {:.10}, \"wbc\": {:.10}, \"z_star\": {:.8}, \"z_drag\": {:.8}, \"r_star_mpc\": {:.8}, \"r_d_mpc\": {:.8}, \"theta_star\": {:.12}, \"params\": {}}}",
        json_escape(res.family.name()),
        b.chi2_total,
        b.chi2_bao,
        b.chi2_cmb,
        b.chi2_sn,
        m_hat_str,
        res.evals,
        h0,
        res.nuisance.omega_m0,
        res.nuisance.omega_b,
        omch2,
        wbc,
        r.z_star,
        r.z_drag,
        r.r_star_mpc,
        r.r_d_mpc,
        r.theta_star,
        format_model_params_json(res.model)
    )
}

fn format_verdict_json(v: &VoletAVerdict) -> String {
    let a0p = match v.a0p {
        A0pDiagnostic::None => "None",
        A0pDiagnostic::WeakHint3Sigma => "WeakHint3Sigma",
        A0pDiagnostic::StrongSignal5Sigma => "StrongSignal5Sigma",
    };
    format!(
        "{{\"primary_label\": \"{}\", \"a0p\": \"{}\", \"a1_trough_refuted\": {}, \"a2_edge_refuted\": {}, \"a3_edge_supported\": {}, \"a4_geometry_gain\": {}, \"a5_inconclusive\": {}}}",
        json_escape(&v.primary_label()),
        a0p,
        v.a1_trough_refuted,
        v.a2_edge_refuted,
        v.a3_edge_supported,
        v.a4_geometry_gain,
        v.a5_inconclusive
    )
}

struct ComboFits {
    label: String,
    fits: [ProfileFitResult; 5],
    chi2_set: ModelChi2Set,
}

fn run_five_fits(
    label: &str,
    like: &CombinedLikelihood<'_>,
    rad: RadiationNu,
    hint: CosmoNuisance,
    max_iter: usize,
) -> Result<ComboFits, String> {
    let f_m0 = profile_fit(ModelFamily::M0Lambda, like, rad, hint, max_iter)?;
    let h0_hint = f_m0.nuisance;
    let ((r_m0p, r_m1), (r_mt, r_cpl)) = rayon::join(
        || {
            rayon::join(
                || profile_fit(ModelFamily::M0pTrough, like, rad, h0_hint, max_iter),
                || profile_fit(ModelFamily::M1Edge, like, rad, h0_hint, max_iter),
            )
        },
        || {
            rayon::join(
                || profile_fit(ModelFamily::MThawHilltop, like, rad, h0_hint, max_iter),
                || profile_fit(ModelFamily::Cpl, like, rad, h0_hint, max_iter),
            )
        },
    );
    let f_m0p = r_m0p?;
    let f_m1 = r_m1?;
    let f_mt = r_mt?;
    let f_cpl = r_cpl?;
    let chi2_set = ModelChi2Set {
        m0: f_m0.breakdown.chi2_total,
        m0p: f_m0p.breakdown.chi2_total,
        m1: f_m1.breakdown.chi2_total,
        m_thaw: f_mt.breakdown.chi2_total,
        cpl: f_cpl.breakdown.chi2_total,
    };
    Ok(ComboFits {
        label: label.to_string(),
        fits: [f_m0, f_m0p, f_m1, f_mt, f_cpl],
        chi2_set,
    })
}

fn format_combo_json(c: &ComboFits, rad: RadiationNu) -> String {
    let s = c.chi2_set;
    let items: Vec<String> = c.fits.iter().map(|f| format_fit_json(f, rad)).collect();
    format!(
        "{{\"dataset\": \"{}\", \"delta_chi2\": {{\"M0_minus_M0p\": {:.8}, \"M0_minus_M1\": {:.8}, \"M0_minus_Mthaw\": {:.8}, \"M0_minus_CPL\": {:.8}, \"M1_minus_CPL\": {:.8}, \"M1_minus_Mthaw\": {:.8}, \"Mthaw_minus_M1\": {:.8}, \"M0_minus_min_M1_Mthaw\": {:.8}}}, \"models\": [{}]}}",
        json_escape(&c.label),
        s.m0 - s.m0p,
        s.m0 - s.m1,
        s.m0 - s.m_thaw,
        s.m0 - s.cpl,
        s.m1 - s.cpl,
        s.m1 - s.m_thaw,
        s.m_thaw - s.m1,
        s.m0 - s.m1.min(s.m_thaw),
        items.join(", ")
    )
}

fn run_eval_mode(
    cfg: &CliConfig,
    bao: Option<&BaoLikelihood>,
    cmb: Option<&CmbCompressedPrior>,
    sns: &[SnLikelihood],
    recomb_model: RecombinationModel,
    rad: RadiationNu,
) -> Result<String, String> {
    let pts_path = cfg
        .points_path
        .as_deref()
        .ok_or_else(|| "eval mode requires --points <path>".to_string())?;
    let txt = fs::read_to_string(pts_path).map_err(|e| format!("read points '{pts_path}': {e}"))?;
    let mut rows = Vec::new();
    for (ln, line) in txt.lines().enumerate() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = s.split_whitespace().collect();
        if toks.len() < 5 {
            return Err(format!(
                "points line {} expects 5 cols (label H0 ombh2 omch2 model)",
                ln + 1
            ));
        }
        let label = toks[0];
        let h0 = parse_f64(toks[1], "H0")?;
        let ombh2 = parse_f64(toks[2], "ombh2")?;
        let omch2 = parse_f64(toks[3], "omch2")?;
        let model = parse_model_spec(toks[4])?;
        let h = h0 / 100.0;
        let omega_m0 = (ombh2 + omch2 + rad.w_nu_m0) / (h * h);
        let nuis = CosmoNuisance {
            omega_m0,
            h,
            omega_b: ombh2,
        };
        let bg = FlatBackground::build(nuis, model, rad)?;
        let like_nosn = CombinedLikelihood {
            bao,
            cmb,
            sn: None,
            recomb_model,
        };
        let b_exact = like_nosn.evaluate(&bg)?;
        let b_fast = like_nosn.evaluate_fast(&bg)?;
        let mut sn_entries = Vec::new();
        for sn in sns {
            let (c_sn, m_hat) = sn.chi2_profiled_m(&bg)?;
            sn_entries.push(format!(
                "\"{}\": {{\"chi2_sn\": {:.10}, \"m_hat\": {:.10}, \"chi2_total\": {:.10}}}",
                json_escape(&sn.name),
                c_sn,
                m_hat,
                b_exact.chi2_bao + b_exact.chi2_cmb + c_sn
            ));
        }
        let r = b_exact.recomb;
        rows.push(format!(
            "{{\"label\": \"{}\", \"H0\": {:.10}, \"omega_b\": {:.10}, \"omega_c\": {:.10}, \"omega_m0\": {:.10}, \"z_star\": {:.8}, \"z_drag\": {:.8}, \"r_star_mpc\": {:.8}, \"r_d_mpc\": {:.8}, \"theta_star\": {:.12}, \"chi2_bao\": {:.10}, \"chi2_cmb\": {:.10}, \"chi2_nosn_exact\": {:.10}, \"chi2_nosn_fast\": {:.10}, \"sn\": {{{}}}}}",
            json_escape(label),
            h0,
            ombh2,
            omch2,
            omega_m0,
            r.z_star,
            r.z_drag,
            r.r_star_mpc,
            r.r_d_mpc,
            r.theta_star,
            b_exact.chi2_bao,
            b_exact.chi2_cmb,
            b_exact.chi2_total,
            b_fast.chi2_total,
            sn_entries.join(", ")
        ));
    }
    Ok(format!(
        "{{\"mode\": \"eval\", \"dz_star\": {:.8}, \"dz_drag\": {:.8}, \"points\": [{}]}}\n",
        cfg.dz_star,
        cfg.dz_drag,
        rows.join(",\n")
    ))
}

fn run_fit_mode(
    cfg: &CliConfig,
    bao: Option<&BaoLikelihood>,
    cmb: Option<&CmbCompressedPrior>,
    sns: &[SnLikelihood],
    recomb_model: RecombinationModel,
    rad: RadiationNu,
) -> Result<String, String> {
    let hint = CosmoNuisance {
        omega_m0: 0.305,
        h: 0.680,
        omega_b: 0.02223,
    };
    let like_nosn = CombinedLikelihood {
        bao,
        cmb,
        sn: None,
        recomb_model,
    };
    let c_nosn = run_five_fits("BAO+CMB (no SN)", &like_nosn, rad, hint, cfg.max_iter)?;
    let mut combos = Vec::with_capacity(1 + sns.len());
    let mut sn_chi2s = Vec::with_capacity(sns.len());
    let nosn_set = c_nosn.chi2_set;
    combos.push(format_combo_json(&c_nosn, rad));
    for sn in sns {
        let like_sn = CombinedLikelihood {
            bao,
            cmb,
            sn: Some(sn),
            recomb_model,
        };
        let c_sn = run_five_fits(
            &format!("BAO+CMB+{}", sn.name),
            &like_sn,
            rad,
            c_nosn.fits[0].nuisance,
            cfg.max_iter,
        )?;
        sn_chi2s.push(c_sn.chi2_set);
        combos.push(format_combo_json(&c_sn, rad));
    }
    let verdict_json = if sn_chi2s.len() == 3 {
        let v = VoletAVerdict::classify(&[sn_chi2s[0], sn_chi2s[1], sn_chi2s[2]], &nosn_set);
        format_verdict_json(&v)
    } else {
        "null".to_string()
    };
    Ok(format!(
        "{{\"mode\": \"fit\", \"dz_star\": {:.8}, \"dz_drag\": {:.8}, \"max_iter\": {}, \"verdict\": {}, \"combinations\": [\n{}\n]}}\n",
        cfg.dz_star,
        cfg.dz_drag,
        cfg.max_iter,
        verdict_json,
        combos.join(",\n")
    ))
}

fn run_real_cov_control_mode(
    cfg: &CliConfig,
    bao: &BaoLikelihood,
    cmb: &CmbCompressedPrior,
    sns: &[SnLikelihood],
    recomb_model: RecombinationModel,
    rad: RadiationNu,
) -> Result<String, String> {
    let raw_truth = cfg
        .truth_spec
        .as_deref()
        .ok_or_else(|| "real-cov-control requires --truth H0,ombh2,omch2,model_spec".to_string())?;
    let parts: Vec<&str> = raw_truth.splitn(4, ',').collect();
    if parts.len() != 4 {
        return Err(format!(
            "--truth expects H0,ombh2,omch2,model_spec, got '{raw_truth}'"
        ));
    }
    let h0 = parse_f64(parts[0], "truth H0")?;
    let ombh2 = parse_f64(parts[1], "truth ombh2")?;
    let omch2 = parse_f64(parts[2], "truth omch2")?;
    let truth_model = parse_model_spec(parts[3])?;
    let h = h0 / 100.0;
    let truth_nuis = CosmoNuisance {
        omega_m0: (ombh2 + omch2 + rad.w_nu_m0) / (h * h),
        h,
        omega_b: ombh2,
    };
    let truth_bg = FlatBackground::build(truth_nuis, truth_model, rad)?;
    let truth_rec = solve_recombination(&truth_bg, recomb_model)?;

    // Generate exact noiseless observables on real BAO redshifts + real 13x13 cov
    let mut bao_vals = Vec::with_capacity(bao.points.len());
    for pt in &bao.points {
        let v = match pt.quantity {
            BaoQuantity::DmOverRd => truth_bg.comoving_distance_mpc(pt.z) / truth_rec.r_d_mpc,
            BaoQuantity::DhOverRd => truth_bg.hubble_distance_mpc(pt.z) / truth_rec.r_d_mpc,
            BaoQuantity::DvOverRd => truth_bg.dv_mpc(pt.z) / truth_rec.r_d_mpc,
        };
        bao_vals.push(v);
    }
    let mock_bao = bao.with_replaced_values(&bao_vals)?;

    let third_truth = match cmb.third_param {
        CmbThirdParam::Wbc => truth_bg.wbc,
        CmbThirdParam::Wm => truth_bg.wbc + rad.w_nu_m0,
    };
    let mock_cmb = cmb.with_replaced_mean([truth_rec.theta_star, ombh2, third_truth]);

    let mut mock_sns = Vec::with_capacity(sns.len());
    for sn in sns {
        let zs: Vec<f64> = sn.points.iter().map(|p| p.z_cmb).collect();
        let dms = truth_bg.comoving_distances_batch(&zs);
        let m_bs: Vec<f64> = sn
            .points
            .iter()
            .zip(dms.iter())
            .map(|(pt, &dm)| 5.0 * ((1.0 + pt.z_hel) * dm).log10() + 25.0 - 19.25)
            .collect();
        mock_sns.push(sn.with_replaced_m_b(&m_bs)?);
    }

    let hint = CosmoNuisance {
        omega_m0: 0.305,
        h: 0.678,
        omega_b: 0.0223,
    };
    let like_nosn = CombinedLikelihood {
        bao: Some(&mock_bao),
        cmb: Some(&mock_cmb),
        sn: None,
        recomb_model,
    };
    let c_nosn = run_five_fits(
        "MOCK(real cov) BAO+CMB",
        &like_nosn,
        rad,
        hint,
        cfg.max_iter,
    )?;
    let nosn_set = c_nosn.chi2_set;
    let mut combos = vec![format_combo_json(&c_nosn, rad)];
    let mut sn_sets = Vec::with_capacity(mock_sns.len());
    for sn in &mock_sns {
        let like_sn = CombinedLikelihood {
            bao: Some(&mock_bao),
            cmb: Some(&mock_cmb),
            sn: Some(sn),
            recomb_model,
        };
        let c_sn = run_five_fits(
            &format!("MOCK(real cov) BAO+CMB+{}", sn.name),
            &like_sn,
            rad,
            hint,
            cfg.max_iter,
        )?;
        sn_sets.push(c_sn.chi2_set);
        combos.push(format_combo_json(&c_sn, rad));
    }
    let verdict_json = if sn_sets.len() == 3 {
        let v = VoletAVerdict::classify(&[sn_sets[0], sn_sets[1], sn_sets[2]], &nosn_set);
        format_verdict_json(&v)
    } else {
        "null".to_string()
    };
    Ok(format!(
        "{{\"mode\": \"real-cov-control\", \"truth\": \"{}\", \"dz_star\": {:.8}, \"dz_drag\": {:.8}, \"verdict\": {}, \"combinations\": [\n{}\n]}}\n",
        json_escape(raw_truth),
        cfg.dz_star,
        cfg.dz_drag,
        verdict_json,
        combos.join(",\n")
    ))
}

fn run() -> Result<(), String> {
    let cfg = parse_args()?;
    let rad = RadiationNu::standard();
    let recomb_model = if cfg.dz_star == 0.0 && cfg.dz_drag == 0.0 {
        RecombinationModel::RecfastBdf
    } else {
        RecombinationModel::RecfastBdfCalibrated {
            dz_star: cfg.dz_star,
            dz_drag: cfg.dz_drag,
        }
    };
    let bao = match (&cfg.bao_mean, &cfg.bao_cov) {
        (Some(m), Some(c)) => Some(load_bao(m, c)?),
        (None, None) => None,
        _ => return Err("both --bao-mean and --bao-cov must be supplied together".into()),
    };
    let cmb = match &cfg.cmb_path {
        Some(p) => Some(load_cmb(p)?),
        None => None,
    };
    let mut sns = Vec::with_capacity(cfg.sn_specs.len());
    for spec in &cfg.sn_specs {
        sns.push(load_sn(spec)?);
    }

    let out_json = match cfg.mode.as_str() {
        "eval" => run_eval_mode(&cfg, bao.as_ref(), cmb.as_ref(), &sns, recomb_model, rad)?,
        "fit" => run_fit_mode(&cfg, bao.as_ref(), cmb.as_ref(), &sns, recomb_model, rad)?,
        "real-cov-control" => {
            let b = bao
                .as_ref()
                .ok_or_else(|| "real-cov-control requires BAO".to_string())?;
            let c = cmb
                .as_ref()
                .ok_or_else(|| "real-cov-control requires CMB".to_string())?;
            run_real_cov_control_mode(&cfg, b, c, &sns, recomb_model, rad)?
        }
        other => {
            return Err(format!(
                "unknown mode '{other}' (expected eval|fit|real-cov-control)"
            ));
        }
    };

    if let Some(out_path) = &cfg.output_path {
        #[allow(clippy::collapsible_if)]
        if let Some(parent) = Path::new(out_path).parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("create dir for '{out_path}': {e}"))?;
            }
        }
        let mut f =
            fs::File::create(out_path).map_err(|e| format!("create output '{out_path}': {e}"))?;
        f.write_all(out_json.as_bytes())
            .map_err(|e| format!("write output '{out_path}': {e}"))?;
    } else {
        print!("{out_json}");
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e}");
            ExitCode::FAILURE
        }
    }
}
