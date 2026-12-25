//! Deterministic multi-start Nelder–Mead + 2-stage full-rank polish profiled-chi^2 optimizer
//! enforcing exact hard parameter boxes from `PREREG_DSW_addendum_G3.md` §2.
//!
//! Deterministic parallel multi-start via workspace `rayon`; zero RNG, zero `unwrap()`/`expect()`.

use rayon::prelude::*;

use crate::background::{CosmoNuisance, DarkEnergyModel, FlatBackground, RadiationNu};
use crate::likelihood::{Chi2Breakdown, CombinedLikelihood};

/// Model family to profile-minimize in Volet A.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelFamily {
    M0Lambda,
    M0pTrough,
    M1Edge,
    MThawHilltop,
    Cpl,
}

impl ModelFamily {
    pub fn name(self) -> &'static str {
        match self {
            ModelFamily::M0Lambda => "M0",
            ModelFamily::M0pTrough => "M0'",
            ModelFamily::M1Edge => "M1",
            ModelFamily::MThawHilltop => "M_thaw",
            ModelFamily::Cpl => "CPL",
        }
    }
}

/// Best-fit profiled minimum result.
#[derive(Debug, Clone)]
pub struct ProfileFitResult {
    pub family: ModelFamily,
    pub nuisance: CosmoNuisance,
    pub model: DarkEnergyModel,
    pub breakdown: Chi2Breakdown,
    pub evals: usize,
}

/// Penalty returned for infeasible points outside hard box or where scalar potential crosses zero.
const PENALTY: f64 = 1.0e18;

fn decode_params(
    family: ModelFamily,
    x: &[f64],
    rad: &RadiationNu,
) -> Result<(CosmoNuisance, DarkEnergyModel), String> {
    if x.len() < 3 {
        return Err("parameter vector too short".into());
    }
    let wbc = x[0];
    let h = x[1];
    let omega_b = x[2];
    let omega_m0 = (wbc + rad.w_nu_m0) / (h * h);
    let nuisance = CosmoNuisance {
        omega_m0,
        h,
        omega_b,
    };
    let model = match family {
        ModelFamily::M0Lambda => DarkEnergyModel::M0Lambda,
        ModelFamily::M0pTrough => {
            if x.len() < 4 {
                return Err("M0' needs 4 parameters".into());
            }
            DarkEnergyModel::M0pTrough { psi_i: x[3] }
        }
        ModelFamily::M1Edge => {
            if x.len() < 5 {
                return Err("M1 needs 5 parameters".into());
            }
            DarkEnergyModel::M1Edge {
                log10_delta: x[3],
                phi_i: x[4],
            }
        }
        ModelFamily::MThawHilltop => {
            if x.len() < 5 {
                return Err("M_thaw needs 5 parameters".into());
            }
            DarkEnergyModel::MThawHilltop {
                k: x[3],
                psi_i_k: x[4],
            }
        }
        ModelFamily::Cpl => {
            if x.len() < 5 {
                return Err("CPL needs 5 parameters".into());
            }
            DarkEnergyModel::Cpl { w0: x[3], wa: x[4] }
        }
    };
    Ok((nuisance, model))
}

/// Clamp parameter vector `(wbc, h, omega_b, ...)` into the hard box of `family`.
fn clamp_to_box(family: ModelFamily, x: &mut [f64]) {
    x[0] = x[0].clamp(0.06, 0.30);
    x[1] = x[1].clamp(0.45, 0.95);
    x[2] = x[2].clamp(0.015, 0.030);
    match family {
        ModelFamily::M0Lambda => {}
        ModelFamily::M0pTrough => {
            x[3] = x[3].clamp(0.0, 1.0);
        }
        ModelFamily::M1Edge => {
            x[3] = x[3].clamp(-6.0, -1.0);
            x[4] = x[4].clamp(-0.30, 1.20);
        }
        ModelFamily::MThawHilltop => {
            x[3] = x[3].clamp(0.1, 3.0);
            x[4] = x[4].clamp(0.0, 0.949);
        }
        ModelFamily::Cpl => {
            x[3] = x[3].clamp(-3.0, 1.0);
            x[4] = x[4].clamp(-3.0, 2.0);
            if x[3] + x[4] >= -1e-4 {
                x[4] = (-1e-4 - x[3]).clamp(-3.0, 2.0);
            }
        }
    }
}

/// Deterministic Nelder–Mead simplex minimizer inside hard box.
fn nelder_mead<F>(
    family: ModelFamily,
    x0: &[f64],
    steps: &[f64],
    max_iter: usize,
    tol_f: f64,
    obj: &mut F,
) -> (Vec<f64>, f64)
where
    F: FnMut(&[f64]) -> f64,
{
    let n = x0.len();
    let mut simplex: Vec<(Vec<f64>, f64)> = Vec::with_capacity(n + 1);
    let mut base = x0.to_vec();
    clamp_to_box(family, &mut base);
    let f0 = obj(&base);
    simplex.push((base.clone(), f0));

    for i in 0..n {
        let mut p = base.clone();
        p[i] += steps[i];
        clamp_to_box(family, &mut p);
        if (p[i] - base[i]).abs() < 1e-12 {
            p[i] = base[i] - steps[i];
            clamp_to_box(family, &mut p);
        }
        let fp = obj(&p);
        simplex.push((p, fp));
    }

    let alpha = 1.0;
    let gamma = 2.0;
    let rho = 0.5;
    let sigma = 0.5;

    for _ in 0..max_iter {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let f_best = simplex[0].1;
        let f_worst = simplex[n].1;
        if (f_worst - f_best).abs() < tol_f {
            break;
        }

        let mut centroid = vec![0.0_f64; n];
        for (p, _) in simplex.iter().take(n) {
            for j in 0..n {
                centroid[j] += p[j];
            }
        }
        for c in &mut centroid {
            *c /= n as f64;
        }

        let worst_p = simplex[n].0.clone();
        let mut xr: Vec<f64> = (0..n)
            .map(|j| centroid[j] + alpha * (centroid[j] - worst_p[j]))
            .collect();
        clamp_to_box(family, &mut xr);
        let fr = obj(&xr);

        if fr < simplex[n - 1].1 && fr >= f_best {
            simplex[n] = (xr, fr);
            continue;
        }

        if fr < f_best {
            let mut xe: Vec<f64> = (0..n)
                .map(|j| centroid[j] + gamma * (xr[j] - centroid[j]))
                .collect();
            clamp_to_box(family, &mut xe);
            let fe = obj(&xe);
            if fe < fr {
                simplex[n] = (xe, fe);
            } else {
                simplex[n] = (xr, fr);
            }
            continue;
        }

        // Contraction
        let mut xc: Vec<f64> = if fr < f_worst {
            (0..n)
                .map(|j| centroid[j] + rho * (xr[j] - centroid[j]))
                .collect()
        } else {
            (0..n)
                .map(|j| centroid[j] + rho * (worst_p[j] - centroid[j]))
                .collect()
        };
        clamp_to_box(family, &mut xc);
        let fc = obj(&xc);
        if fc < f_worst.min(fr) {
            simplex[n] = (xc, fc);
            continue;
        }

        // Shrink toward best vertex
        let best_p = simplex[0].0.clone();
        #[allow(clippy::needless_range_loop)]
        for k in 1..=n {
            let mut p: Vec<f64> = (0..n)
                .map(|j| best_p[j] + sigma * (simplex[k].0[j] - best_p[j]))
                .collect();
            clamp_to_box(family, &mut p);
            let fp = obj(&p);
            simplex[k] = (p, fp);
        }
    }

    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    simplex[0].clone()
}

/// Deterministic coarse basin-discovery grid covering the full pre-registered hard box
/// of each model family, plus local simplex step sizes around a CMB-aligned basin point.
fn coarse_grid_and_steps(
    family: ModelFamily,
    wbc_hint: f64,
    h_hint: f64,
    wb_hint: f64,
) -> (Vec<Vec<f64>>, Vec<f64>) {
    match family {
        ModelFamily::M0Lambda => (
            vec![vec![wbc_hint, h_hint, wb_hint], vec![0.142, 0.68, 0.02235]],
            vec![0.0015, 0.004, 0.00015],
        ),
        ModelFamily::M0pTrough => (
            [0.0, 0.25, 0.50, 0.75, 0.92]
                .into_iter()
                .map(|psi| vec![wbc_hint, h_hint, wb_hint, psi])
                .collect(),
            vec![0.0012, 0.003, 0.00015, 0.08],
        ),
        ModelFamily::M1Edge => {
            let mut grid = Vec::with_capacity(20);
            for &ld in &[-5.5, -3.8, -2.2, -1.1] {
                for &phi in &[-0.25, -0.04, 0.18, 0.48, 0.85] {
                    grid.push(vec![wbc_hint, h_hint, wb_hint, ld, phi]);
                }
            }
            (grid, vec![0.0012, 0.0025, 0.00015, 0.18, 0.07])
        }
        ModelFamily::MThawHilltop => {
            let mut grid = Vec::with_capacity(16);
            for &k in &[0.4, 1.1, 1.9, 2.8] {
                for &pk in &[0.08, 0.32, 0.58, 0.82] {
                    grid.push(vec![wbc_hint, h_hint, wb_hint, k, pk]);
                }
            }
            (grid, vec![0.0012, 0.0025, 0.00015, 0.18, 0.07])
        }
        ModelFamily::Cpl => {
            let mut grid = Vec::with_capacity(16);
            for &w0 in &[-1.15, -0.85, -0.60, -0.35] {
                for &wa in &[-2.20, -1.20, -0.40, 0.20] {
                    if w0 + wa < -0.02 {
                        grid.push(vec![wbc_hint, h_hint, wb_hint, w0, wa]);
                    }
                }
            }
            (grid, vec![0.0012, 0.0025, 0.00015, 0.08, 0.18])
        }
    }
}

/// Place a starting seed onto the CMB compressed-prior manifold `(wbc, omega_b, theta_*)`
/// by scanning a coarse `h` ladder and bisecting the valid sign-change interval.
/// Handles steep hilltop models cleanly even when extreme `h` values cross `V = 0`.
fn align_seed_to_cmb(
    family: ModelFamily,
    like: &CombinedLikelihood<'_>,
    rad: RadiationNu,
    seed: &[f64],
) -> Vec<f64> {
    let mut out = seed.to_vec();
    let Some(cmb) = like.cmb else {
        return out;
    };
    let wbc_target = match cmb.third_param {
        crate::likelihood::CmbThirdParam::Wbc => cmb.mean[2],
        crate::likelihood::CmbThirdParam::Wm => cmb.mean[2] - rad.w_nu_m0,
    };
    out[0] = wbc_target.clamp(0.06, 0.30);
    out[2] = cmb.mean[1].clamp(0.015, 0.030);
    let target = cmb.mean[0];

    let theta_err = |h_try: f64| -> Option<f64> {
        let mut x = out.clone();
        x[1] = h_try;
        let (nuis, model) = decode_params(family, &x, &rad).ok()?;
        let bg = FlatBackground::build(nuis, model, rad).ok()?;
        let rec = crate::recombination::solve_recombination_fast(&bg, like.recomb_model).ok()?;
        if rec.theta_star.is_finite() {
            Some(rec.theta_star - target)
        } else {
            None
        }
    };

    // Ladder search finds the first valid bracketing interval where theta_*(h) crosses target.
    const H_LADDER: [f64; 8] = [0.54, 0.59, 0.64, 0.68, 0.72, 0.76, 0.81, 0.86];
    let mut prev: Option<(f64, f64)> = None;
    let mut bracket: Option<(f64, f64, f64)> = None;
    for &h_try in &H_LADDER {
        if let Some(err) = theta_err(h_try) {
            #[allow(clippy::collapsible_if)]
            if let Some((h_p, e_p)) = prev {
                if e_p * err <= 0.0 {
                    bracket = Some((h_p, h_try, e_p));
                    break;
                }
            }
            prev = Some((h_try, err));
        }
    }

    let Some((mut lo, mut hi, e_lo)) = bracket else {
        return out;
    };
    for _ in 0..9 {
        let mid = 0.5 * (lo + hi);
        let Some(e_mid) = theta_err(mid) else {
            break;
        };
        if e_lo * e_mid <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    out[1] = 0.5 * (lo + hi);
    out
}

fn eval_objective(
    family: ModelFamily,
    like: &CombinedLikelihood<'_>,
    rad: RadiationNu,
    x: &[f64],
) -> f64 {
    let Ok((nuis, model)) = decode_params(family, x, &rad) else {
        return PENALTY;
    };
    let Ok(bg) = FlatBackground::build(nuis, model, rad) else {
        return PENALTY;
    };
    match like.evaluate_fast(&bg) {
        Ok(b) if b.chi2_total.is_finite() => b.chi2_total,
        _ => PENALTY,
    }
}

/// Profile-minimize `chi^2` for `family` over `(omega_m0, h, omega_b, shape_params...)`.
///
/// Stage 1 evaluates a deterministic coarse grid aligned to the CMB acoustic manifold across
/// the full hard box (in parallel via `rayon`) to discover all competing local basins.
/// Stage 2 refines the top-2 lowest-chi^2 seeds in parallel with Nelder–Mead, followed by
/// two fresh full-rank polish restarts at decreasing scales.
pub fn profile_fit(
    family: ModelFamily,
    like: &CombinedLikelihood<'_>,
    rad: RadiationNu,
    nuisance_hint: CosmoNuisance,
    max_iter_per_seed: usize,
) -> Result<ProfileFitResult, String> {
    let wbc_hint = (nuisance_hint.omega_m0 * nuisance_hint.h * nuisance_hint.h - rad.w_nu_m0)
        .clamp(0.08, 0.25);
    let (grid, steps) =
        coarse_grid_and_steps(family, wbc_hint, nuisance_hint.h, nuisance_hint.omega_b);

    // Stage 1: global CMB-manifold coarse scan (deterministic parallel map, fixed order sort).
    let mut ranked: Vec<(usize, Vec<f64>, f64)> = grid
        .par_iter()
        .enumerate()
        .map(|(idx, seed)| {
            let aligned = align_seed_to_cmb(family, like, rad, seed);
            let f_val = eval_objective(family, like, rad, &aligned);
            (idx, aligned, f_val)
        })
        .collect();
    ranked.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));

    let top_k = if family == ModelFamily::M0Lambda {
        1
    } else {
        ranked.len().min(3)
    };
    let top_seeds: Vec<Vec<f64>> = ranked.into_iter().take(top_k).map(|(_, x, _)| x).collect();

    // Stage 2: refine top-k coarse winners in parallel.
    let refine_iters = (max_iter_per_seed * 3 / 2).max(150);
    let seed_results: Vec<(Vec<f64>, f64, usize)> = top_seeds
        .par_iter()
        .map(|seed| {
            let mut local_evals = 0usize;
            let mut f = |x: &[f64]| {
                local_evals += 1;
                eval_objective(family, like, rad, x)
            };
            let (x_opt, f_opt) = nelder_mead(family, seed, &steps, refine_iters, 1e-5, &mut f);
            (x_opt, f_opt, local_evals)
        })
        .collect();

    let mut evals: usize = grid.len() + seed_results.iter().map(|r| r.2).sum::<usize>();
    let best_seed = seed_results
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .ok_or_else(|| format!("profile_fit failed for {}", family.name()))?;

    let mut cur_x = best_seed.0;
    let mut cur_f = best_seed.1;

    // Two fresh full-rank Nelder–Mead polish restarts at decreasing scales (cures box-face collapse
    // and converges tightly along the narrow CMB theta_* acoustic ridge).
    let polish_iters = (max_iter_per_seed * 2).max(200);
    for &(scale, tol_f) in &[(0.25, 1e-6), (0.04, 1e-8)] {
        let p_steps: Vec<f64> = steps.iter().map(|&s| scale * s).collect();
        let mut f = |x: &[f64]| {
            evals += 1;
            eval_objective(family, like, rad, x)
        };
        let (x_new, f_new) = nelder_mead(family, &cur_x, &p_steps, polish_iters, tol_f, &mut f);
        if f_new < cur_f {
            cur_x = x_new;
            cur_f = f_new;
        }
    }

    let (nuisance, model) = decode_params(family, &cur_x, &rad)?;
    let bg = FlatBackground::build(nuisance, model, rad)?;
    let breakdown = like.evaluate(&bg)?;
    if !breakdown.chi2_total.is_finite() {
        return Err(format!("non-finite final chi2 for {}", family.name()));
    }

    Ok(ProfileFitResult {
        family,
        nuisance,
        model,
        breakdown,
        evals,
    })
}
