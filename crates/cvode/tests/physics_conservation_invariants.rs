//! Closed-form physics conservation & symplectic-accuracy invariants for `cvode::Cvode`.
//!
//! Covers stiff chemical kinetics (Robertson), Lotka-Volterra logarithmic Hamiltonian,
//! large-amplitude nonlinear pendulum (with small-angle negative control), and the
//! Kepler two-body problem (energy, angular momentum, and Laplace-Runge-Lenz vector).

use cvode::{Cvode, Method, Task};
use nvector::SerialVector;

#[test]
fn robertson_stiff_mass_conservation_and_positivity() {
    let rhs = |_t: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
        yd[0] = -0.04 * y[0] + 1.0e4 * y[1] * y[2];
        yd[1] = 0.04 * y[0] - 1.0e4 * y[1] * y[2] - 3.0e7 * y[1] * y[1];
        yd[2] = 3.0e7 * y[1] * y[1];
        Ok(())
    };
    let mut cv = Cvode::builder(Method::Bdf)
        .rtol(1.0e-10)
        .atol(1.0e-14)
        .max_steps(500_000)
        .build(rhs, 0.0, SerialVector::from_slice(&[1.0, 0.0, 0.0]))
        .expect("robertson builder");

    for &tout in &[0.4_f64, 4.0, 40.0, 400.0, 4000.0] {
        let (_t, y) = cv.solve(tout, Task::Normal).expect("robertson solve");
        let mass_err = (y[0] + y[1] + y[2] - 1.0).abs();
        assert!(mass_err < 1.0e-11, "t={tout}: mass_err={mass_err:e}");
        assert!(
            y[0] > 0.0 && y[1] > 0.0 && y[2] > 0.0,
            "t={tout}: positivity violated y={y:?}"
        );
    }
}

fn lotka_volterra_drift(rtol: f64) -> f64 {
    let (alpha, beta, gamma, delta) = (1.5_f64, 1.0_f64, 3.0_f64, 1.0_f64);
    let hamiltonian =
        |x: f64, y: f64| -> f64 { delta * x - gamma * x.ln() + beta * y - alpha * y.ln() };
    let rhs = move |_t: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
        yd[0] = alpha * y[0] - beta * y[0] * y[1];
        yd[1] = delta * y[0] * y[1] - gamma * y[1];
        Ok(())
    };
    let (x0, y0) = (2.0_f64, 3.0_f64);
    let h0 = hamiltonian(x0, y0);
    let mut cv = Cvode::builder(Method::Adams)
        .rtol(rtol)
        .atol(1.0e-14)
        .max_steps(500_000)
        .build(rhs, 0.0, SerialVector::from_slice(&[x0, y0]))
        .expect("lotka-volterra builder");

    let mut max_rel_drift = 0.0_f64;
    for k in 1..=20 {
        let (_t, y) = cv
            .solve(k as f64, Task::Normal)
            .expect("lotka-volterra solve");
        let rel = (hamiltonian(y[0], y[1]) - h0).abs() / h0.abs();
        max_rel_drift = max_rel_drift.max(rel);
    }
    max_rel_drift
}

#[test]
fn lotka_volterra_logarithmic_hamiltonian_conservation() {
    let coarse = lotka_volterra_drift(1.0e-6);
    let tight = lotka_volterra_drift(1.0e-11);
    assert!(tight < 1.0e-8, "tight drift={tight:e}");
    assert!(
        tight < coarse * 1.0e-2,
        "expected >=100x drift reduction: coarse={coarse:e}, tight={tight:e}"
    );
}

#[test]
fn nonlinear_pendulum_energy_and_small_angle_negative_control() {
    let g_over_l = 9.81_f64;
    let exact_energy =
        |theta: f64, omega: f64| -> f64 { 0.5 * omega * omega + g_over_l * (1.0 - theta.cos()) };
    let linear_proxy =
        |theta: f64, omega: f64| -> f64 { 0.5 * omega * omega + 0.5 * g_over_l * theta * theta };
    let rhs = move |_t: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
        yd[0] = y[1];
        yd[1] = -g_over_l * y[0].sin();
        Ok(())
    };
    let theta0 = 2.0_f64;
    let e0 = exact_energy(theta0, 0.0);
    let mut cv = Cvode::builder(Method::Adams)
        .rtol(1.0e-11)
        .atol(1.0e-14)
        .max_steps(500_000)
        .build(rhs, 0.0, SerialVector::from_slice(&[theta0, 0.0]))
        .expect("pendulum builder");

    let mut max_rel_exact = 0.0_f64;
    let mut max_rel_proxy = 0.0_f64;
    for k in 1..=30 {
        let (_t, y) = cv
            .solve(0.5 * (k as f64), Task::Normal)
            .expect("pendulum solve");
        max_rel_exact = max_rel_exact.max((exact_energy(y[0], y[1]) - e0).abs() / e0);
        max_rel_proxy = max_rel_proxy.max((linear_proxy(y[0], y[1]) - e0).abs() / e0);
    }
    assert!(
        max_rel_exact < 1.0e-8,
        "exact energy drift={max_rel_exact:e}"
    );
    // Negative control: small-angle harmonic proxy must fail badly at theta0 = 2.0 rad.
    assert!(
        max_rel_proxy > 0.10,
        "negative control should fail by >10%: proxy_err={max_rel_proxy:e}"
    );
}

#[test]
fn kepler_two_body_energy_angular_momentum_and_lrl_eccentricity() {
    let ecc = 0.5_f64;
    let y0 = [1.0 - ecc, 0.0, 0.0, ((1.0 + ecc) / (1.0 - ecc)).sqrt()];
    let rhs = |_t: f64, y: &[f64], yd: &mut [f64]| -> Result<(), String> {
        let r2 = y[0] * y[0] + y[1] * y[1];
        let inv_r3 = r2.powf(-1.5);
        yd[0] = y[2];
        yd[1] = y[3];
        yd[2] = -y[0] * inv_r3;
        yd[3] = -y[1] * inv_r3;
        Ok(())
    };
    let invariants = |y: &[f64]| -> (f64, f64, f64) {
        let r = (y[0] * y[0] + y[1] * y[1]).sqrt();
        let v2 = y[2] * y[2] + y[3] * y[3];
        let e = 0.5 * v2 - 1.0 / r;
        let lz = y[0] * y[3] - y[1] * y[2];
        // Laplace-Runge-Lenz vector A = v x L - r_hat for planar mu=1 orbit:
        let ax = y[3] * lz - y[0] / r;
        let ay = -y[2] * lz - y[1] / r;
        let lrl_norm = (ax * ax + ay * ay).sqrt();
        (e, lz, lrl_norm)
    };
    let (e0, l0, a0) = invariants(&y0);
    assert!((e0 + 0.5).abs() < 1.0e-12);
    assert!((l0 - (1.0 - ecc * ecc).sqrt()).abs() < 1.0e-12);
    assert!((a0 - ecc).abs() < 1.0e-12);

    let mut cv = Cvode::builder(Method::Adams)
        .rtol(1.0e-11)
        .atol(1.0e-14)
        .max_steps(500_000)
        .build(rhs, 0.0, SerialVector::from_slice(&y0))
        .expect("kepler builder");

    let period = 2.0 * std::f64::consts::PI;
    for k in 1..=16 {
        let tout = period * (k as f64) / 16.0;
        let (_t, y) = cv.solve(tout, Task::Normal).expect("kepler solve");
        let (e, lz, lrl) = invariants(&y);
        assert!((e - e0).abs() < 1.0e-7, "t={tout}: dE={:e}", (e - e0).abs());
        assert!(
            (lz - l0).abs() < 1.0e-7,
            "t={tout}: dL={:e}",
            (lz - l0).abs()
        );
        assert!(
            (lrl - a0).abs() < 1.0e-7,
            "t={tout}: d|A|={:e}",
            (lrl - a0).abs()
        );
    }
    let (_t, y_end) = cv.solve(period, Task::Normal).expect("kepler full period");
    let pos_err = ((y_end[0] - y0[0]).powi(2) + (y_end[1] - y0[1]).powi(2)).sqrt();
    assert!(pos_err < 1.0e-6, "orbit closure error={pos_err:e}");
}
