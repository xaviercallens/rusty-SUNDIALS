//! Exact Gaussian likelihoods (Cholesky factorization, zero `unwrap()`) for Volet A:
//! - BAO (`DM_over_rs`, `DH_over_rs`, `DV_over_rs`) reusing `qf_bao_distances::BaoQuantity`
//! - SNe Ia with exact analytical absolute-magnitude `M` profiling
//! - 3-parameter compressed CMB Gaussian prior on `(theta_*, omega_b, omega_bc)`

use qf_bao_distances::{BaoDataset, BaoPoint, BaoQuantity};

use crate::background::FlatBackground;
use crate::recombination::{
    RecombinationModel, RecombinationObservables, solve_recombination, solve_recombination_fast,
};

/// Lower-triangular Cholesky factor `L` of a symmetric positive-definite covariance matrix `C = L L^T`.
#[derive(Debug, Clone)]
pub struct CholeskyFactor {
    n: usize,
    l: Vec<f64>, // row-major n x n
}

impl CholeskyFactor {
    /// Compute the Cholesky factorization of an `n x n` symmetric positive-definite matrix.
    pub fn from_cov(cov: &[Vec<f64>]) -> Result<Self, String> {
        let n = cov.len();
        if n == 0 {
            return Err("empty covariance matrix".into());
        }
        for (i, row) in cov.iter().enumerate() {
            if row.len() != n {
                return Err(format!(
                    "covariance row {i} has len {}, expected {n}",
                    row.len()
                ));
            }
        }
        let mut l = vec![0.0_f64; n * n];
        for i in 0..n {
            for j in 0..=i {
                let mut sum = cov[i][j];
                if !sum.is_finite() {
                    return Err(format!("non-finite covariance entry at ({i}, {j})"));
                }
                if i != j
                    && (cov[i][j] - cov[j][i]).abs()
                        > 1e-10 * (cov[i][i].abs() * cov[j][j].abs()).sqrt().max(1e-30)
                {
                    return Err(format!("covariance matrix not symmetric at ({i}, {j})"));
                }
                for k in 0..j {
                    sum -= l[i * n + k] * l[j * n + k];
                }
                if i == j {
                    if sum <= 0.0 || !sum.is_finite() {
                        return Err(format!(
                            "covariance not positive-definite at pivot {i} (sum={sum:e})"
                        ));
                    }
                    l[i * n + j] = sum.sqrt();
                } else {
                    l[i * n + j] = sum / l[j * n + j];
                }
            }
        }
        Ok(Self { n, l })
    }

    pub fn dim(&self) -> usize {
        self.n
    }

    /// Solve `L y = b` (forward substitution).
    pub fn solve_lower(&self, b: &[f64]) -> Result<Vec<f64>, String> {
        if b.len() != self.n {
            return Err(format!("vector len {} != Cholesky dim {}", b.len(), self.n));
        }
        let mut y = vec![0.0_f64; self.n];
        for i in 0..self.n {
            let mut sum = b[i];
            for j in 0..i {
                sum -= self.l[i * self.n + j] * y[j];
            }
            y[i] = sum / self.l[i * self.n + i];
        }
        Ok(y)
    }

    /// Exact quadratic form `r^T C^{-1} r = ||L^{-1} r||_2^2`.
    pub fn quad_form(&self, r: &[f64]) -> Result<f64, String> {
        let y = self.solve_lower(r)?;
        Ok(y.iter().map(|&v| v * v).sum())
    }

    /// Exact bilinear form `a^T C^{-1} b = (L^{-1} a) . (L^{-1} b)`.
    pub fn dot_inv(&self, a: &[f64], b: &[f64]) -> Result<f64, String> {
        let ya = self.solve_lower(a)?;
        let yb = self.solve_lower(b)?;
        Ok(ya.iter().zip(yb.iter()).map(|(&x, &y)| x * y).sum())
    }
}

/// Gaussian BAO likelihood (`DM/r_d`, `DH/r_d`, `DV/r_d`).
#[derive(Debug, Clone)]
pub struct BaoLikelihood {
    pub points: Vec<BaoPoint>,
    chol: CholeskyFactor,
}

impl BaoLikelihood {
    pub fn new(points: Vec<BaoPoint>, cov: &[Vec<f64>]) -> Result<Self, String> {
        if points.len() != cov.len() {
            return Err(format!(
                "BAO points ({}) != cov dim ({})",
                points.len(),
                cov.len()
            ));
        }
        let chol = CholeskyFactor::from_cov(cov)?;
        Ok(Self { points, chol })
    }

    /// Construct directly from `qf_bao_distances::BaoDataset`.
    pub fn from_qf_bao(ds: &BaoDataset) -> Result<Self, String> {
        Self::new(ds.points.clone(), &ds.cov)
    }

    /// Clone this BAO likelihood preserving its exact Cholesky covariance while replacing
    /// the data vector values (used for noiseless synthetic controls on real covariances).
    pub fn with_replaced_values(&self, new_values: &[f64]) -> Result<Self, String> {
        if new_values.len() != self.points.len() {
            return Err(format!(
                "BAO replacement values ({}) != points ({})",
                new_values.len(),
                self.points.len()
            ));
        }
        let mut pts = self.points.clone();
        for (pt, &v) in pts.iter_mut().zip(new_values.iter()) {
            pt.value = v;
        }
        Ok(Self {
            points: pts,
            chol: self.chol.clone(),
        })
    }

    /// Evaluate exact BAO chi^2 given background and recombination `r_d`.
    pub fn chi2(&self, bg: &FlatBackground, r_d_mpc: f64) -> Result<f64, String> {
        if !(r_d_mpc.is_finite() && r_d_mpc > 0.0) {
            return Err(format!("invalid r_d={r_d_mpc}"));
        }
        let zs: Vec<f64> = self.points.iter().map(|p| p.z).collect();
        let dms = bg.comoving_distances_batch(&zs);
        let mut resid = Vec::with_capacity(self.points.len());
        for (pt, dm) in self.points.iter().zip(dms.iter()) {
            let pred = match pt.quantity {
                BaoQuantity::DmOverRd => dm / r_d_mpc,
                BaoQuantity::DhOverRd => bg.hubble_distance_mpc(pt.z) / r_d_mpc,
                BaoQuantity::DvOverRd => {
                    let dh = bg.hubble_distance_mpc(pt.z);
                    (pt.z * dm * dm * dh).cbrt() / r_d_mpc
                }
            };
            resid.push(pred - pt.value);
        }
        self.chol.quad_form(&resid)
    }
}

/// One supernova Ia data point `(z_cmb, z_hel, m_b)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnPoint {
    pub z_cmb: f64,
    pub z_hel: f64,
    pub m_b: f64,
}

/// Precision representation for `SnLikelihood`: either Cholesky factor `L` of covariance `C`
/// or direct symmetric inverse covariance `C^{-1}` (as distributed by DES-Dovekie).
#[derive(Debug, Clone)]
enum SnPrecision {
    Cholesky {
        chol: CholeskyFactor,
        /// Precomputed `L^{-1} 1`.
        l_inv_ones: Vec<f64>,
    },
    InvCov {
        n: usize,
        /// Row-major `n x n` symmetric inverse covariance `C^{-1}`.
        inv_cov: Vec<f64>,
        /// Precomputed `C^{-1} 1`.
        c_inv_ones: Vec<f64>,
    },
}

/// Generic SNe Ia Gaussian likelihood with **exact analytical absolute-magnitude `M` profiling**.
///
/// For `Delta_i = m_{b,i} - mu_theory(z_i)`:
///   `M_hat = (1^T C^{-1} Delta) / (1^T C^{-1} 1)`,
///   `chi2_SN = (Delta - M_hat 1)^T C^{-1} (Delta - M_hat 1)`.
#[derive(Debug, Clone)]
pub struct SnLikelihood {
    pub name: String,
    pub points: Vec<SnPoint>,
    prec: SnPrecision,
    /// Precomputed `1^T C^{-1} 1`.
    ones_c_inv_ones: f64,
}

impl SnLikelihood {
    pub fn new(
        name: impl Into<String>,
        points: Vec<SnPoint>,
        cov: &[Vec<f64>],
    ) -> Result<Self, String> {
        if points.len() != cov.len() {
            return Err(format!(
                "SN points ({}) != cov dim ({})",
                points.len(),
                cov.len()
            ));
        }
        let chol = CholeskyFactor::from_cov(cov)?;
        let ones = vec![1.0_f64; points.len()];
        let l_inv_ones = chol.solve_lower(&ones)?;
        let ones_c_inv_ones: f64 = l_inv_ones.iter().map(|&v| v * v).sum();
        if !(ones_c_inv_ones.is_finite() && ones_c_inv_ones > 0.0) {
            return Err("invalid 1^T C^{-1} 1 in SnLikelihood".into());
        }
        Ok(Self {
            name: name.into(),
            points,
            prec: SnPrecision::Cholesky { chol, l_inv_ones },
            ones_c_inv_ones,
        })
    }

    /// Construct directly from a pre-inverted symmetric `n x n` inverse covariance matrix `C^{-1}`
    /// (row-major flat `Vec<f64>` of length `n * n`, e.g. DES-Dovekie `covtot_inv_000.npz`).
    pub fn from_inv_cov(
        name: impl Into<String>,
        points: Vec<SnPoint>,
        inv_cov: Vec<f64>,
    ) -> Result<Self, String> {
        let n = points.len();
        if n == 0 {
            return Err("empty SN point list".into());
        }
        if inv_cov.len() != n * n {
            return Err(format!(
                "SN inv_cov len ({}) != n*n ({})",
                inv_cov.len(),
                n * n
            ));
        }
        let mut c_inv_ones = vec![0.0_f64; n];
        for i in 0..n {
            let row = &inv_cov[i * n..(i + 1) * n];
            let mut sum = 0.0_f64;
            for &v in row {
                if !v.is_finite() {
                    return Err(format!("non-finite inv_cov entry in row {i}"));
                }
                sum += v;
            }
            c_inv_ones[i] = sum;
        }
        let ones_c_inv_ones: f64 = c_inv_ones.iter().sum();
        if !(ones_c_inv_ones.is_finite() && ones_c_inv_ones > 0.0) {
            return Err("invalid 1^T C^{-1} 1 in SnLikelihood::from_inv_cov".into());
        }
        Ok(Self {
            name: name.into(),
            points,
            prec: SnPrecision::InvCov {
                n,
                inv_cov,
                c_inv_ones,
            },
            ones_c_inv_ones,
        })
    }

    /// Clone this SN likelihood preserving its exact covariance/inverse-covariance and redshifts
    /// while replacing observed magnitudes (for noiseless synthetic controls on real covariances).
    pub fn with_replaced_m_b(&self, new_m_b: &[f64]) -> Result<Self, String> {
        if new_m_b.len() != self.points.len() {
            return Err(format!(
                "SN replacement m_b ({}) != points ({})",
                new_m_b.len(),
                self.points.len()
            ));
        }
        let mut pts = self.points.clone();
        for (pt, &m) in pts.iter_mut().zip(new_m_b.iter()) {
            pt.m_b = m;
        }
        Ok(Self {
            name: self.name.clone(),
            points: pts,
            prec: self.prec.clone(),
            ones_c_inv_ones: self.ones_c_inv_ones,
        })
    }

    /// Evaluate exact analytically `M`-profiled `(chi2_sn, m_hat)`.
    pub fn chi2_profiled_m(&self, bg: &FlatBackground) -> Result<(f64, f64), String> {
        let zs: Vec<f64> = self.points.iter().map(|p| p.z_cmb).collect();
        let dms = bg.comoving_distances_batch(&zs);
        let mut delta = Vec::with_capacity(self.points.len());
        for (pt, &dm) in self.points.iter().zip(dms.iter()) {
            let dl_mpc = (1.0 + pt.z_hel) * dm;
            let mu_th = 5.0 * dl_mpc.log10() + 25.0;
            if !mu_th.is_finite() {
                return Err(format!("non-finite distance modulus at z={}", pt.z_cmb));
            }
            delta.push(pt.m_b - mu_th);
        }
        match &self.prec {
            SnPrecision::Cholesky { chol, l_inv_ones } => {
                let y = chol.solve_lower(&delta)?;
                let b_dot: f64 = y
                    .iter()
                    .zip(l_inv_ones.iter())
                    .map(|(&yi, &oi)| yi * oi)
                    .sum();
                let m_hat = b_dot / self.ones_c_inv_ones;
                // Compute ||L^{-1}(Delta - m_hat * 1)||_2^2 directly to avoid catastrophic cancellation
                // (crucial when |M| ~ 19.3 and a_quad ~ 10^7-10^9 for full Pantheon+/DES-Dovekie catalogs).
                let chi2: f64 = y
                    .iter()
                    .zip(l_inv_ones.iter())
                    .map(|(&yi, &oi)| {
                        let r = yi - m_hat * oi;
                        r * r
                    })
                    .sum();
                Ok((chi2, m_hat))
            }
            SnPrecision::InvCov {
                n,
                inv_cov,
                c_inv_ones,
            } => {
                let b_dot: f64 = delta
                    .iter()
                    .zip(c_inv_ones.iter())
                    .map(|(&di, &oi)| di * oi)
                    .sum();
                let m_hat = b_dot / self.ones_c_inv_ones;
                // Shift residuals r = Delta - m_hat * 1 before quadratic contraction to prevent cancellation.
                let r: Vec<f64> = delta.iter().map(|&di| di - m_hat).collect();
                let mut chi2 = 0.0_f64;
                let dim = *n;
                for i in 0..dim {
                    let row = &inv_cov[i * dim..(i + 1) * dim];
                    let ri = r[i];
                    chi2 += ri * ri * row[i];
                    let mut off = 0.0_f64;
                    for j in (i + 1)..dim {
                        off += row[j] * r[j];
                    }
                    chi2 += 2.0 * ri * off;
                }
                Ok((chi2, m_hat))
            }
        }
    }
}

/// Interpretation of the 3rd component of the compressed CMB prior vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmbThirdParam {
    /// Primary G4 definition (`PREREG_DSW_addendum_G3.md` §3-2): `omega_bc = omega_b + omega_c`
    /// strictly excluding massive neutrinos (zero double-counting).
    Wbc,
    /// Secondary diagnostic: `omega_m = omega_b + omega_c + omega_nu` (DESI DR2 Eq. A1 printed value).
    Wm,
}

/// 3-parameter compressed CMB Gaussian prior on `(theta_*, omega_b, omega_bc [or omega_m])`.
#[derive(Debug, Clone)]
pub struct CmbCompressedPrior {
    pub mean: [f64; 3],
    pub third_param: CmbThirdParam,
    chol: CholeskyFactor,
}

impl CmbCompressedPrior {
    pub fn new(mean: [f64; 3], cov: [[f64; 3]; 3]) -> Result<Self, String> {
        Self::new_with_mode(mean, cov, CmbThirdParam::Wbc)
    }

    pub fn new_with_mode(
        mean: [f64; 3],
        cov: [[f64; 3]; 3],
        third_param: CmbThirdParam,
    ) -> Result<Self, String> {
        let rows: Vec<Vec<f64>> = cov.iter().map(|r| r.to_vec()).collect();
        let chol = CholeskyFactor::from_cov(&rows)?;
        Ok(Self {
            mean,
            third_param,
            chol,
        })
    }

    /// Clone this CMB prior preserving its exact covariance while replacing the mean vector.
    pub fn with_replaced_mean(&self, new_mean: [f64; 3]) -> Self {
        Self {
            mean: new_mean,
            third_param: self.third_param,
            chol: self.chol.clone(),
        }
    }

    /// Evaluate exact 3-parameter compressed CMB chi^2.
    pub fn chi2(&self, bg: &FlatBackground, rec: &RecombinationObservables) -> Result<f64, String> {
        let third_val = match self.third_param {
            CmbThirdParam::Wbc => bg.wbc,
            CmbThirdParam::Wm => bg.wbc + bg.rad.w_nu_m0,
        };
        let r = [
            rec.theta_star - self.mean[0],
            bg.nuisance.omega_b - self.mean[1],
            third_val - self.mean[2],
        ];
        self.chol.quad_form(&r)
    }
}

/// Breakdown of a single likelihood evaluation.
#[derive(Debug, Clone, Copy)]
pub struct Chi2Breakdown {
    pub chi2_total: f64,
    pub chi2_bao: f64,
    pub chi2_cmb: f64,
    pub chi2_sn: f64,
    pub m_hat: Option<f64>,
    pub recomb: RecombinationObservables,
}

/// Combined Volet A likelihood (`BAO + CMB` optionally plus one SN catalog).
#[derive(Debug, Clone)]
pub struct CombinedLikelihood<'a> {
    pub bao: Option<&'a BaoLikelihood>,
    pub cmb: Option<&'a CmbCompressedPrior>,
    pub sn: Option<&'a SnLikelihood>,
    pub recomb_model: RecombinationModel,
}

impl<'a> CombinedLikelihood<'a> {
    fn evaluate_with_recomb(
        &self,
        bg: &FlatBackground,
        recomb: RecombinationObservables,
    ) -> Result<Chi2Breakdown, String> {
        let chi2_bao = match self.bao {
            Some(b) => b.chi2(bg, recomb.r_d_mpc)?,
            None => 0.0,
        };
        let chi2_cmb = match self.cmb {
            Some(c) => c.chi2(bg, &recomb)?,
            None => 0.0,
        };
        let (chi2_sn, m_hat) = match self.sn {
            Some(s) => {
                let (val, mh) = s.chi2_profiled_m(bg)?;
                (val, Some(mh))
            }
            None => (0.0, None),
        };
        let chi2_total = chi2_bao + chi2_cmb + chi2_sn;
        if !chi2_total.is_finite() {
            return Err("non-finite total chi^2".into());
        }
        Ok(Chi2Breakdown {
            chi2_total,
            chi2_bao,
            chi2_cmb,
            chi2_sn,
            m_hat,
            recomb,
        })
    }

    /// Evaluate total chi^2 using exact direct CVODE BDF recombination.
    pub fn evaluate(&self, bg: &FlatBackground) -> Result<Chi2Breakdown, String> {
        let recomb = solve_recombination(bg, self.recomb_model)?;
        self.evaluate_with_recomb(bg, recomb)
    }

    /// Evaluate total chi^2 using cached 7×7 Chebyshev CVODE-built Recfast surface (for optimizer inner loop).
    pub fn evaluate_fast(&self, bg: &FlatBackground) -> Result<Chi2Breakdown, String> {
        let recomb = solve_recombination_fast(bg, self.recomb_model)?;
        self.evaluate_with_recomb(bg, recomb)
    }
}
