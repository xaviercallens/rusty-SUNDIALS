//! Adaptive Eisenstat-Walker (1996) forcing term controller for Inexact Newton-Krylov solves.
//!
//! Implements Priority 3 of `TODO.md`: dynamically tightens the inner linear Krylov tolerance
//! `eta_k` as the outer nonlinear Newton residual `||F(x_k)||` converges, preventing oversolving
//! far from the solution while recovering superlinear/quadratic convergence near the root.
//!
//! Reference:
//! S. C. Eisenstat & H. F. Walker, "Choosing the Forcing Terms in an Inexact Newton Method",
//! SIAM J. Sci. Comput., 17(1), 16–32 (1996).

/// Selection rule for the adaptive Eisenstat-Walker forcing sequence `{eta_k}`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EisenstatWalkerPolicy {
    /// Choice 1 (Eisenstat-Walker 1996, eq. 2.2):
    /// `eta_k = | ||F(x_k)|| - ||F(x_{k-1}) + J(x_{k-1}) s_{k-1}|| | / ||F(x_{k-1})||`
    /// with golden-ratio safeguard exponent `(1 + sqrt(5)) / 2`.
    Choice1,
    /// Choice 2 (Eisenstat-Walker 1996, eq. 2.6):
    /// `eta_k = gamma * (||F(x_k)|| / ||F(x_{k-1})||)^alpha`
    /// with `gamma in (0, 1]` and `alpha in (1, 2]`.
    Choice2 { gamma: f64, alpha: f64 },
}

/// Configuration and state for the adaptive Eisenstat-Walker forcing controller.
#[derive(Debug, Clone, PartialEq)]
pub struct EisenstatWalkerForcing {
    policy: EisenstatWalkerPolicy,
    eta_max: f64,
    eta_min: f64,
    safeguard_threshold: f64,
    current_eta: f64,
    prev_residual_norm: Option<f64>,
    step_count: usize,
}

impl EisenstatWalkerForcing {
    /// Construct a validated controller with explicit tolerances `[eta_min, eta_max]`.
    pub fn new(
        policy: EisenstatWalkerPolicy,
        eta_init: f64,
        eta_min: f64,
        eta_max: f64,
    ) -> Result<Self, &'static str> {
        if !eta_min.is_finite() || !eta_max.is_finite() || !eta_init.is_finite() {
            return Err("forcing tolerances must be finite");
        }
        if eta_min <= 0.0 || eta_max >= 1.0 || eta_min > eta_max {
            return Err("require 0 < eta_min <= eta_max < 1");
        }
        if let EisenstatWalkerPolicy::Choice2 { gamma, alpha } = policy {
            if !gamma.is_finite() || !alpha.is_finite() || gamma <= 0.0 || gamma > 1.0 {
                return Err("Choice2 requires 0 < gamma <= 1");
            }
            if alpha <= 1.0 || alpha > 2.0 {
                return Err("Choice2 requires 1 < alpha <= 2");
            }
        }
        let clamped_init = eta_init.clamp(eta_min, eta_max);
        Ok(Self {
            policy,
            eta_max,
            eta_min,
            safeguard_threshold: 0.1,
            current_eta: clamped_init,
            prev_residual_norm: None,
            step_count: 0,
        })
    }

    /// Standard CVODE-compatible Choice 2 defaults (`gamma = 0.9`, `alpha = 2.0`, `eta in [1e-6, 0.5]`).
    pub fn default_choice2() -> Self {
        Self::new(
            EisenstatWalkerPolicy::Choice2 {
                gamma: 0.9,
                alpha: 2.0,
            },
            0.5,
            1e-6,
            0.5,
        )
        .expect("default Eisenstat-Walker Choice2 parameters are valid")
    }

    /// Return the current inner Krylov tolerance `eta_k`.
    pub fn current_eta(&self) -> f64 {
        self.current_eta
    }

    /// Return the number of Newton residual updates recorded so far.
    pub fn step_count(&self) -> usize {
        self.step_count
    }

    /// Reset controller history between outer time steps while keeping configuration intact.
    pub fn reset(&mut self, eta_init: f64) {
        self.current_eta = eta_init.clamp(self.eta_min, self.eta_max);
        self.prev_residual_norm = None;
        self.step_count = 0;
    }

    /// Update `eta_k` given the new outer nonlinear residual norm `||F(x_k)||` and,
    /// for Choice 1, the linear model residual `||F(x_{k-1}) + J(x_{k-1}) s_{k-1}||`.
    pub fn update(
        &mut self,
        residual_norm: f64,
        linear_model_residual: Option<f64>,
    ) -> Result<f64, &'static str> {
        if !residual_norm.is_finite() || residual_norm < 0.0 {
            return Err("residual_norm must be finite and non-negative");
        }
        if let Some(lin_res) = linear_model_residual {
            if !lin_res.is_finite() || lin_res < 0.0 {
                return Err("linear_model_residual must be finite and non-negative");
            }
        }

        self.step_count += 1;
        let Some(prev_norm) = self.prev_residual_norm else {
            self.prev_residual_norm = Some(residual_norm);
            return Ok(self.current_eta);
        };

        if prev_norm <= 0.0 {
            self.prev_residual_norm = Some(residual_norm);
            self.current_eta = self.eta_min;
            return Ok(self.current_eta);
        }

        let prev_eta = self.current_eta;
        let (raw_eta, safeguard_bound) = match self.policy {
            EisenstatWalkerPolicy::Choice1 => {
                let model_res = linear_model_residual.unwrap_or(0.0);
                let eta_a = (residual_norm - model_res).abs() / prev_norm;
                let golden = 0.5 * (1.0 + 5.0_f64.sqrt());
                (eta_a, prev_eta.powf(golden))
            }
            EisenstatWalkerPolicy::Choice2 { gamma, alpha } => {
                let ratio = residual_norm / prev_norm;
                let eta_a = gamma * ratio.powf(alpha);
                (eta_a, gamma * prev_eta.powf(alpha))
            }
        };

        let safeguarded = if safeguard_bound > self.safeguard_threshold {
            raw_eta.max(safeguard_bound)
        } else {
            raw_eta
        };

        self.current_eta = safeguarded.clamp(self.eta_min, self.eta_max);
        self.prev_residual_norm = Some(residual_norm);
        Ok(self.current_eta)
    }
}

/// Precision tier for mixed-precision inner Krylov solves (`TODO.md` Priority 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrecisionTier {
    /// Coarse initial Newton iterations (`eta_k > fp16_threshold`).
    Fp8 = 0,
    /// Intermediate Newton iterations (`fp32_threshold < eta_k <= fp16_threshold`).
    Fp16 = 1,
    /// Final high-accuracy Newton iterations (`eta_k <= fp32_threshold`).
    Fp32 = 2,
}

/// Monotone multi-precision escalation controller (`Fp8 -> Fp16 -> Fp32`) driven by
/// the Eisenstat-Walker forcing term `eta_k`.
#[derive(Debug, Clone)]
pub struct AdaptivePrecisionSchedule {
    fp16_threshold: f64,
    fp32_threshold: f64,
    current: PrecisionTier,
}

impl AdaptivePrecisionSchedule {
    /// Construct a validated multi-precision schedule requiring
    /// `0 < fp32_threshold < fp16_threshold < 1`.
    pub fn new(fp16_threshold: f64, fp32_threshold: f64) -> Result<Self, &'static str> {
        if !fp16_threshold.is_finite()
            || !fp32_threshold.is_finite()
            || fp32_threshold <= 0.0
            || fp32_threshold >= fp16_threshold
            || fp16_threshold >= 1.0
        {
            return Err(
                "precision thresholds must satisfy 0 < fp32_threshold < fp16_threshold < 1",
            );
        }
        Ok(Self {
            fp16_threshold,
            fp32_threshold,
            current: PrecisionTier::Fp8,
        })
    }

    /// Standard CVODE mixed-precision thresholds (`fp16 <= 0.1`, `fp32 <= 1e-2`).
    pub fn default_schedule() -> Self {
        Self {
            fp16_threshold: 0.1,
            fp32_threshold: 1e-2,
            current: PrecisionTier::Fp8,
        }
    }

    /// Current active precision tier.
    pub fn current(&self) -> PrecisionTier {
        self.current
    }

    /// Reset to `PrecisionTier::Fp8` at the start of a new Newton solve.
    pub fn reset(&mut self) {
        self.current = PrecisionTier::Fp8;
    }

    /// Update precision tier from forcing term `eta_k`, enforcing monotone non-decreasing escalation.
    pub fn update(&mut self, eta_k: f64) -> Result<PrecisionTier, &'static str> {
        if !eta_k.is_finite() || eta_k < 0.0 {
            return Err("eta_k must be finite and non-negative");
        }
        let candidate = if eta_k <= self.fp32_threshold {
            PrecisionTier::Fp32
        } else if eta_k <= self.fp16_threshold {
            PrecisionTier::Fp16
        } else {
            PrecisionTier::Fp8
        };
        if candidate > self.current {
            self.current = candidate;
        }
        Ok(self.current)
    }
}

/// Summary telemetry recorded across Newton iterations when adaptive forcing is enabled on `Cvode`.
#[derive(Debug, Clone, PartialEq)]
pub struct ForcingTelemetry {
    pub updates: usize,
    pub min_eta: f64,
    pub last_eta: f64,
    pub fp8_iters: usize,
    pub fp16_iters: usize,
    pub fp32_iters: usize,
    pub peak_tier: PrecisionTier,
}

impl Default for ForcingTelemetry {
    fn default() -> Self {
        Self {
            updates: 0,
            min_eta: f64::INFINITY,
            last_eta: 0.0,
            fp8_iters: 0,
            fp16_iters: 0,
            fp32_iters: 0,
            peak_tier: PrecisionTier::Fp8,
        }
    }
}

impl ForcingTelemetry {
    pub(crate) fn record(&mut self, eta: f64, tier: PrecisionTier) {
        self.updates += 1;
        if eta < self.min_eta {
            self.min_eta = eta;
        }
        self.last_eta = eta;
        match tier {
            PrecisionTier::Fp8 => self.fp8_iters += 1,
            PrecisionTier::Fp16 => self.fp16_iters += 1,
            PrecisionTier::Fp32 => self.fp32_iters += 1,
        }
        if tier > self.peak_tier {
            self.peak_tier = tier;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice2_tightens_superlinearly_as_residual_converges() {
        let mut ew = EisenstatWalkerForcing::default_choice2();
        let e0 = ew.update(1.0, None).unwrap();
        assert!((e0 - 0.5).abs() < 1e-12);

        // Residual drops 10x -> raw = 0.9 * 0.01 = 0.009, safeguard = 0.9 * 0.25 = 0.225 > 0.1
        let e1 = ew.update(0.1, None).unwrap();
        assert!(
            (e1 - 0.225).abs() < 1e-12,
            "safeguard should prevent premature oversolving: {e1}"
        );

        // Next 10x drop -> safeguard = 0.9 * 0.225^2 = 0.0455625 <= 0.1, so raw = 0.009 takes over!
        let e2 = ew.update(0.01, None).unwrap();
        assert!(
            (e2 - 0.009).abs() < 1e-12,
            "superlinear tightening expected: {e2}"
        );

        // Next 100x drop -> clamps cleanly at eta_min = 1e-6
        let e3 = ew.update(1e-6, None).unwrap();
        assert!((e3 - 1e-6).abs() < 1e-12);
        assert!(e3 < e2 && e2 < e1 && e1 < e0);
    }

    #[test]
    fn choice1_tracks_local_linear_model_accuracy_with_golden_safeguard() {
        let mut ew =
            EisenstatWalkerForcing::new(EisenstatWalkerPolicy::Choice1, 0.5, 1e-5, 0.8).unwrap();
        ew.update(10.0, None).unwrap();
        // Accurate linear model: ||F(x_1)|| = 1.0, ||F(x_0) + J s_0|| = 0.95 -> raw = 0.005,
        // golden safeguard = 0.5^1.6180339... ~= 0.3258 > 0.1
        let e1 = ew.update(1.0, Some(0.95)).unwrap();
        let expected_guard = 0.5_f64.powf(0.5 * (1.0 + 5.0_f64.sqrt()));
        assert!((e1 - expected_guard).abs() < 1e-12);

        // Diverging outer step clamps cleanly at eta_max = 0.8
        let e2 = ew.update(50.0, Some(0.1)).unwrap();
        assert!((e2 - 0.8).abs() < 1e-12);
    }

    #[test]
    fn negative_controls_reject_invalid_parameters_and_nonfinite_residuals() {
        assert!(
            EisenstatWalkerForcing::new(EisenstatWalkerPolicy::Choice1, 0.2, 0.0, 0.5).is_err()
        );
        assert!(
            EisenstatWalkerForcing::new(EisenstatWalkerPolicy::Choice1, 0.2, 0.6, 0.5).is_err()
        );
        assert!(
            EisenstatWalkerForcing::new(
                EisenstatWalkerPolicy::Choice2 {
                    gamma: 1.5,
                    alpha: 2.0
                },
                0.2,
                1e-4,
                0.5
            )
            .is_err()
        );
        assert!(
            EisenstatWalkerForcing::new(
                EisenstatWalkerPolicy::Choice2 {
                    gamma: 0.9,
                    alpha: 0.5
                },
                0.2,
                1e-4,
                0.5
            )
            .is_err()
        );

        let mut ew = EisenstatWalkerForcing::default_choice2();
        assert!(ew.update(-1.0, None).is_err());
        assert!(ew.update(f64::NAN, None).is_err());
        assert!(ew.update(1.0, Some(f64::INFINITY)).is_err());
    }
}
