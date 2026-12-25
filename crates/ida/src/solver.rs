use sundials_core::Real;

/// A fixed-step Backward Euler prototype for DAE residuals, NOT a general IDA solver.
///
/// It does one fixed-point iteration per step (no Newton-Krylov, no Nordsieck array, no variable
/// order/step size, no error control beyond the fixed-point residual). It approximates `dF/dy ~ 1`
/// (see the fixed-point loop in `solve`), which is only valid for mildly stiff residuals. Treat it
/// as a placeholder for a real IDA port, not as a replacement for it; `CvodeSolver` in the `cvode`
/// crate is the tested, variable-order solver in this repository.
pub struct IdaSolver<F> {
    pub t: Real,
    pub y: Vec<Real>,
    pub yp: Vec<Real>, // y prime (derivative)
    residual_func: F,
    rtol: Real,
    atol: Real,
    max_steps: usize,
}

impl<F> IdaSolver<F>
where
    // The residual function computes: res = F(t, y, y')
    F: Fn(Real, &[Real], &[Real], &mut [Real]) -> Result<(), String> + Send + Sync,
{
    pub fn new(residual_func: F, t0: Real, y0: &[Real], yp0: &[Real]) -> Self {
        Self {
            t: t0,
            y: y0.to_vec(),
            yp: yp0.to_vec(),
            residual_func,
            rtol: 1e-4,
            atol: 1e-8,
            max_steps: 500,
        }
    }

    pub fn tolerances(mut self, rtol: Real, atol: Real) -> Self {
        self.rtol = rtol;
        self.atol = atol;
        self
    }

    /// Perform a simplified BDF implicit step.
    /// In a full implementation, this uses a robust Nordsieck array and Newton-Krylov solver.
    /// Here we implement a simplified Backward Euler step: y_{n+1} = y_n + h * y'_{n+1}
    pub fn solve(&mut self, t_final: Real, h: Real) -> Result<(Real, &[Real]), String> {
        // Validate step size before touching state.
        if !h.is_finite() || h <= 0.0 {
            return Err("Invalid step size: must be finite and strictly positive".into());
        }

        let n = self.y.len();
        let mut t_curr = self.t;
        let mut steps = 0;

        while t_curr < t_final && steps < self.max_steps {
            let h_step = (t_final - t_curr).min(h);
            t_curr += h_step;

            // Fixed-point iteration for the implicit solve
            // We need to find y_next and yp_next such that F(t_next, y_next, yp_next) = 0
            // and y_next = y_curr + h * yp_next  => yp_next = (y_next - y_curr) / h

            let mut y_next = self.y.clone();
            let mut yp_next = self.yp.clone();
            let mut iter = 0;
            let mut diff = 1.0;

            while diff > self.rtol && iter < 100 {
                let mut res = vec![0.0; n];
                (self.residual_func)(t_curr, &y_next, &yp_next, &mut res)?;

                // Simple gradient descent / fixed-point update
                // (In production, this is a full Newton solve with a Jacobian)
                let mut max_diff = 0.0_f64;
                for i in 0..n {
                    // Update y_next using a pseudo-Newton step.
                    // Assumes dF/dy ~ 1.0 and dF/dy' ~ 1.0
                    let c_j = 1.0 / h_step; // The SUNDIALS c_j factor
                    let delta_y = -res[i] / (1.0 + c_j);

                    let new_y = y_next[i] + delta_y;
                    let new_yp = (new_y - self.y[i]) / h_step;

                    let d = delta_y.abs() / (self.atol + self.rtol * y_next[i].abs());
                    if d > max_diff {
                        max_diff = d;
                    }

                    y_next[i] = new_y;
                    yp_next[i] = new_yp;
                }

                diff = max_diff;
                iter += 1;
            }

            if iter == 100 {
                return Err("IDA implicit solver failed to converge".into());
            }

            self.y.copy_from_slice(&y_next);
            self.yp.copy_from_slice(&yp_next);
            self.t = t_curr;
            steps += 1;
        }

        Ok((self.t, &self.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ida_simple_ode() {
        // Solve y' = -y as an implicit DAE: F(t, y, y') = y' + y = 0
        let res_func = |_t: Real, y: &[Real], yp: &[Real], res: &mut [Real]| {
            res[0] = yp[0] + y[0];
            Ok(())
        };

        let y0 = [1.0];
        let yp0 = [-1.0];
        let mut solver = IdaSolver::new(res_func, 0.0, &y0, &yp0);

        solver.solve(0.01, 0.001).unwrap();

        // Exact solution: y(t) = exp(-t). At t=0.01, y ~ 0.9900498
        assert!((solver.y[0] - 0.99).abs() < 1e-2);
    }

    #[test]
    fn test_ida_solve_invalid_step_sizes() {
        // Solve y' = -y as an implicit DAE: F(t, y, y') = y' + y = 0
        let res_func = |_t: Real, y: &[Real], yp: &[Real], res: &mut [Real]| {
            res[0] = yp[0] + y[0];
            Ok(())
        };

        let y0 = [1.0];
        let yp0 = [-1.0];

        // Test zero step size
        {
            let mut solver = IdaSolver::new(res_func, 0.0, &y0, &yp0);
            assert!(solver.solve(0.01, 0.0).is_err());
        }

        // Test negative step size
        {
            let mut solver = IdaSolver::new(res_func, 0.0, &y0, &yp0);
            assert!(solver.solve(0.01, -0.001).is_err());
        }

        // Test NaN step size
        {
            let mut solver = IdaSolver::new(res_func, 0.0, &y0, &yp0);
            assert!(solver.solve(0.01, f64::NAN).is_err());
        }

        // Test infinity step size
        {
            let mut solver = IdaSolver::new(res_func, 0.0, &y0, &yp0);
            assert!(solver.solve(0.01, f64::INFINITY).is_err());
        }
    }
}
