//! Born-CHSH Phase A cross-validation example for rusty-SUNDIALS / Veridials.
//!
//! Independently checks negative controls N1-N4 and predictions P1 and P3 of
//! `BornCHSH.lean` (SocrateAI-Scientific-FrustratedMatter PR #12) with
//! deterministic `sundials-provenance` receipts and unit tests (`test = true`).
//!
//! Tier: [X] (IEEE-754 f64 floating-point numerical validation against the
//! Lean 4 certificate `S_(1,1,1,1/3) <= 8/3 - delta^4 / 6`).

use std::f64::consts::PI;
use std::path::Path;

/// Classical optimum over real signs ±1 for weights (1, 1, 1, w) and holonomy `phi`.
pub fn s_classical(w: f64, phi: f64) -> f64 {
    let c = phi.cos();
    if c >= 0.0 {
        3.0 + w * c
    } else {
        let wc = w * c.abs();
        3.0 + wc - 2.0 * wc.min(1.0)
    }
}

/// Exact unconstrained optimum S^B(phi) = S^U1(phi) on |z| = 1 via 4096-grid + golden-section.
pub fn s_born_unconstrained(w: f64, phi: f64) -> (f64, f64) {
    let f = |theta: f64| -> f64 {
        let t1 = (2.0 + 2.0 * theta.cos()).max(0.0).sqrt();
        let t2 = (1.0 + w * w + 2.0 * w * (theta + phi).cos())
            .max(0.0)
            .sqrt();
        t1 + t2
    };

    let n = 4096;
    let mut best_th = -PI;
    let mut best_val = f64::NEG_INFINITY;
    for i in 0..=n {
        let th = -PI + (2.0 * PI) * (i as f64) / (n as f64);
        let v = f(th);
        if v > best_val {
            best_val = v;
            best_th = th;
        }
    }

    let h = 2.0 * PI / (n as f64);
    let mut a = best_th - h;
    let mut b = best_th + h;
    let inv_phi = (5.0_f64.sqrt() - 1.0) / 2.0;
    for _ in 0..80 {
        let c = b - inv_phi * (b - a);
        let d = a + inv_phi * (b - a);
        if f(c) > f(d) {
            b = d;
        } else {
            a = c;
        }
    }
    let th_opt = 0.5 * (a + b);
    (f(th_opt), th_opt)
}

/// Exact maximization of S_(1,1,1,w) under the symplectic floor
/// |Im<u0, Jv0>| >= delta and |Im<u0, Jv1>| >= delta in C^2.
///
/// Fixing u0 = (1, 0) by unitary symmetry, Jv_k = (r_k + i*s_k, q_k) with
/// |s_k| >= delta and |q_k|^2 = 1 - r_k^2 - s_k^2. For fixed r0, r1 in
/// [-sqrt(1 - delta^2), sqrt(1 - delta^2)], minimizing Re<Jv0, Jv1> over
/// |s_k| >= delta yields exact minimum r0*r1 - sqrt((1 - r0^2)*(1 - r1^2))
/// by Cauchy-Schwarz (attained with opposite signs of s0, s1 and parallel
/// (|s_k|, |q_k|)). Uses a 200x200 global scan followed by local refinement.
pub fn s_born_symplectic_floor(w: f64, delta: f64) -> f64 {
    if delta >= 1.0 {
        return 1.0 + w;
    }
    let max_r = (1.0 - delta * delta).sqrt();
    let eval = |r0: f64, r1: f64| -> f64 {
        let min_re = r0 * r1 - ((1.0 - r0 * r0) * (1.0 - r1 * r1)).max(0.0).sqrt();
        let norm_sq = 1.0 + w * w - 2.0 * w * min_re;
        r0 + r1 + norm_sq.max(0.0).sqrt()
    };

    let steps = 200;
    let mut best = f64::NEG_INFINITY;
    let mut best_r0 = 0.0;
    let mut best_r1 = 0.0;
    for i in 0..=steps {
        let r0 = -max_r + 2.0 * max_r * (i as f64) / (steps as f64);
        for j in 0..=steps {
            let r1 = -max_r + 2.0 * max_r * (j as f64) / (steps as f64);
            let v = eval(r0, r1);
            if v > best {
                best = v;
                best_r0 = r0;
                best_r1 = r1;
            }
        }
    }

    let mut step = 2.0 * max_r / (steps as f64);
    for _ in 0..60 {
        let mut improved = false;
        for dr0 in [-step, 0.0, step] {
            for dr1 in [-step, 0.0, step] {
                let nr0 = (best_r0 + dr0).clamp(-max_r, max_r);
                let nr1 = (best_r1 + dr1).clamp(-max_r, max_r);
                let v = eval(nr0, nr1);
                if v > best {
                    best = v;
                    best_r0 = nr0;
                    best_r1 = nr1;
                    improved = true;
                }
            }
        }
        if !improved {
            step *= 0.5;
        }
    }
    best
}

fn main() {
    let prov = sundials_provenance::build_info();
    let prereg_runtime = Path::new("examples/PREREG_BORN_CHSH_PHASE_A.md");
    let runtime_hash = sundials_provenance::hash_file(prereg_runtime).ok();

    println!("=== VERIDIALS PROVENANCE (rusty-SUNDIALS) ===");
    println!("PROVENANCE_JSON={}", prov.to_json());
    if let Some(ref h) = runtime_hash {
        println!("PREREG_RUNTIME_SHA256={h}");
    }

    println!("\n=== RUST (veridials / rusty-SUNDIALS) — TÉMOINS NÉGATIFS (N1 à N4) ===");

    // N1 : Phi = 0 (sans frustration)
    for &w in &[0.2, 1.0 / 3.0, 1.0] {
        let sc = s_classical(w, 0.0);
        let (sb, _) = s_born_unconstrained(w, 0.0);
        let diff = (sb - sc).abs();
        assert!(diff < 1e-10, "Échec N1 pour w={w}: diff={diff}");
        println!("  [OK] N1 (Φ=0, w={w:.4}): S^C={sc:.12}, S^B={sb:.12}, |Δ|={diff:.2e}");
    }

    // N2 : w = 0 (arbre ouvert)
    for &phi in &[0.0, PI / 2.0, PI] {
        let sc = s_classical(0.0, phi);
        let (sb, _) = s_born_unconstrained(0.0, phi);
        let diff = (sb - 3.0).abs();
        assert!(
            diff < 1e-10 && (sc - 3.0).abs() < 1e-10,
            "Échec N2 pour phi={phi}"
        );
        println!("  [OK] N2 (w=0, Φ={phi:.4}): S^C={sc:.12}, S^B={sb:.12}");
    }

    // N3 : delta = 1 (plancher saturé)
    let s_n3 = s_born_symplectic_floor(1.0 / 3.0, 1.0);
    let lean_n3 = 8.0 / 3.0 - 1.0 / 6.0;
    assert!(
        s_n3 <= 4.0 / 3.0 + 1e-10 && s_n3 < lean_n3,
        "Échec N3: {s_n3}"
    );
    println!(
        "  [OK] N3 (δ=1, w=1/3): S_max={s_n3:.12} <= 4/3 ({:.12}) < Borne Lean ({lean_n3:.12})",
        4.0 / 3.0
    );

    // N4 : Sous-seuil w = 0.25 < 1/3 à Phi = pi
    let sc_n4 = s_classical(0.25, PI);
    let (sb_n4, _) = s_born_unconstrained(0.25, PI);
    assert!(
        (sb_n4 - sc_n4).abs() < 1e-10,
        "Échec N4: diff={}",
        sb_n4 - sc_n4
    );
    println!(
        "  [OK] N4 (w=0.25, Φ=π): S^C={sc_n4:.12}, S^B={sb_n4:.12}, Δ={:.2e}",
        sb_n4 - sc_n4
    );

    println!("\n=== RUST (veridials / rusty-SUNDIALS) — PRÉDICTIONS P1 ET P3 ===");
    let (sb_p1, _) = s_born_unconstrained(0.05, PI / 2.0);
    let sc_p1 = s_classical(0.05, PI / 2.0);
    assert!(sb_p1 > sc_p1 + 1e-4, "Échec P1");
    println!(
        "  [OK] P1 (w=0.05, Φ=π/2): S^B={sb_p1:.12} > S^C={sc_p1:.12} (avantage={:+.12e})",
        sb_p1 - sc_p1
    );

    for &delta in &[0.0, 0.2, 0.4, 0.6, 1.0] {
        let s_p3 = s_born_symplectic_floor(1.0 / 3.0, delta);
        let lean_bound = 8.0 / 3.0 - delta.powi(4) / 6.0;
        assert!(
            s_p3 <= lean_bound + 1e-9,
            "VIOLATION BORNE LEAN P3 à δ={delta}: {s_p3} > {lean_bound}"
        );
        println!(
            "  [OK] P3 (w=1/3, δ={delta:.1}): S_max={s_p3:.12} <= Borne Lean ({lean_bound:.12})"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_control_n1_no_frustration() {
        for &w in &[0.2, 1.0 / 3.0, 1.0] {
            let sc = s_classical(w, 0.0);
            let (sb, _) = s_born_unconstrained(w, 0.0);
            assert!((sb - sc).abs() < 1e-10);
            assert!((sc - (3.0 + w)).abs() < 1e-14);
        }
    }

    #[test]
    fn negative_control_n2_open_tree() {
        for &phi in &[0.0, PI / 2.0, PI] {
            let sc = s_classical(0.0, phi);
            let (sb, _) = s_born_unconstrained(0.0, phi);
            assert!((sb - 3.0).abs() < 1e-10);
            assert!((sc - 3.0).abs() < 1e-10);
        }
    }

    #[test]
    fn negative_control_n3_saturated_floor() {
        let s = s_born_symplectic_floor(1.0 / 3.0, 1.0);
        assert!((s - 4.0 / 3.0).abs() < 1e-14);
        assert!(s < 8.0 / 3.0 - 1.0 / 6.0);
    }

    #[test]
    fn negative_control_n4_sub_threshold() {
        let sc = s_classical(0.25, PI);
        let (sb, _) = s_born_unconstrained(0.25, PI);
        assert!((sc - 2.75).abs() < 1e-14);
        assert!((sb - sc).abs() < 1e-10);
    }

    #[test]
    fn prediction_p1_no_threshold_for_interior_phi() {
        let (sb, _) = s_born_unconstrained(0.05, PI / 2.0);
        let sc = s_classical(0.05, PI / 2.0);
        assert!(sb > sc + 3e-3);
    }

    #[test]
    fn prediction_p3_respects_lean_bound_and_exact_closed_form() {
        for &delta in &[0.0, 0.2, 0.4, 0.6, 1.0] {
            let s = s_born_symplectic_floor(1.0 / 3.0, delta);
            let lean = 8.0 / 3.0 - delta.powi(4) / 6.0;
            let closed = 2.0 * (1.0 - delta * delta).max(0.0).sqrt()
                + (2.0 / 3.0) * (1.0 + 3.0 * delta * delta).sqrt();
            assert!(s <= lean + 1e-9);
            assert!((s - closed).abs() < 1e-12);
        }
    }

    #[test]
    fn provenance_json_is_nonempty() {
        let j = sundials_provenance::build_info().to_json();
        assert!(j.contains("\"git_sha\""));
        assert!(j.contains("\"crate_version\""));
    }
}
