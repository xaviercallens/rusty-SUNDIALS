//! Integration tests for Priority 3: Adaptive Eisenstat-Walker forcing & `Fp8 -> Fp16 -> Fp32`
//! precision scheduling inside `Cvode`.

use cvode::{
    AdaptivePrecisionSchedule, Cvode, EisenstatWalkerForcing, Method, PrecisionTier, Task,
};
use nvector::SerialVector;

#[test]
fn adaptive_precision_schedule_enforces_monotone_escalation_and_negative_controls() {
    assert!(AdaptivePrecisionSchedule::new(0.01, 0.1).is_err());
    assert!(AdaptivePrecisionSchedule::new(1.2, 0.1).is_err());
    assert!(AdaptivePrecisionSchedule::new(0.2, 0.0).is_err());

    let mut sched = AdaptivePrecisionSchedule::new(0.1, 0.01).unwrap();
    assert_eq!(sched.current(), PrecisionTier::Fp8);
    assert_eq!(sched.update(0.5).unwrap(), PrecisionTier::Fp8);
    assert_eq!(sched.update(0.05).unwrap(), PrecisionTier::Fp16);
    // Monotone guard: temporary uptick in eta_k must not downgrade active precision mid-Newton
    assert_eq!(sched.update(0.4).unwrap(), PrecisionTier::Fp16);
    assert_eq!(sched.update(0.005).unwrap(), PrecisionTier::Fp32);
    assert!(sched.update(-0.1).is_err());
    assert!(sched.update(f64::NAN).is_err());

    sched.reset();
    assert_eq!(sched.current(), PrecisionTier::Fp8);
}

#[test]
fn cvode_stiff_dahlquist_with_eisenstat_walker_matches_baseline_and_escalates_precision() {
    let rhs = |_t: f64, y: &[f64], ydot: &mut [f64]| -> Result<(), String> {
        ydot[0] = -1000.0 * y[0];
        Ok(())
    };

    let mut base = Cvode::builder(Method::Bdf)
        .rtol(1e-8)
        .atol(1e-12)
        .build(rhs, 0.0, SerialVector::from_slice(&[1.0]))
        .unwrap();
    let (_, y_base) = base.solve(0.05, Task::Normal).unwrap();
    let y_base_val = y_base[0];

    let mut tracked = Cvode::builder(Method::Bdf)
        .rtol(1e-8)
        .atol(1e-12)
        .build(rhs, 0.0, SerialVector::from_slice(&[1.0]))
        .unwrap();
    assert!(tracked.forcing_telemetry().is_none());
    tracked.enable_eisenstat_walker_forcing(
        EisenstatWalkerForcing::default_choice2(),
        AdaptivePrecisionSchedule::default_schedule(),
    );
    let (_, y_tracked) = tracked.solve(0.05, Task::Normal).unwrap();
    let y_tracked_val = y_tracked[0];

    assert!((y_tracked_val - y_base_val).abs() < 1e-14);
    let tel = tracked.forcing_telemetry().unwrap();
    assert!(tel.updates > 0);
    assert!(tel.min_eta.is_finite() && tel.min_eta <= 0.5);
    assert!(tel.peak_tier >= PrecisionTier::Fp8);
}

#[test]
fn cvode_stiff_robertson_kinetics_with_eisenstat_walker_preserves_mass_conservation() {
    let rhs = |_t: f64, y: &[f64], ydot: &mut [f64]| -> Result<(), String> {
        let (y1, y2, y3) = (y[0], y[1], y[2]);
        ydot[0] = -0.04 * y1 + 1.0e4 * y2 * y3;
        ydot[1] = 0.04 * y1 - 1.0e4 * y2 * y3 - 3.0e7 * y2 * y2;
        ydot[2] = 3.0e7 * y2 * y2;
        Ok(())
    };

    let mut solver = Cvode::builder(Method::Bdf)
        .rtol(1e-6)
        .atol(1e-10)
        .max_steps(5000)
        .build(rhs, 0.0, SerialVector::from_slice(&[1.0, 0.0, 0.0]))
        .unwrap();
    solver.enable_eisenstat_walker_forcing(
        EisenstatWalkerForcing::default_choice2(),
        AdaptivePrecisionSchedule::default_schedule(),
    );
    let (_t, y) = solver.solve(40.0, Task::Normal).unwrap();
    let mass = y[0] + y[1] + y[2];
    assert!(
        (mass - 1.0).abs() < 1e-6,
        "Robertson mass conservation failed: {mass}"
    );
    let tel = solver.forcing_telemetry().unwrap();
    assert!(tel.updates >= 10);
    assert!(
        tel.min_eta < 0.1,
        "expected forcing tightening on Robertson"
    );
    assert!(
        tel.peak_tier >= PrecisionTier::Fp16,
        "expected precision escalation to at least Fp16 on stiff Robertson"
    );
}
