//! Flat FLRW background with photons, 2 massless + 1 massive neutrino (sum m_nu = 0.06 eV),
//! and all five pre-registered dark-energy models (`M0`, `M0'`, `M1`, `M_thaw`, `CPL`).
//!
//! Scalar-field backgrounds are solved via `rusty-SUNDIALS` CVODE BDF (orders 1–5) with Brent
//! shooting for exact flat closure `E^2(z = 0) = 1`.

use cvode::{Cvode, Method, Task};
use dsw_cosmology_ode::{LAM_S, Z_INI, brentq, m1_shape};
use nvector::SerialVector;
use qf_bao_distances::{C_KM_S, HUBBLE_DISTANCE_H1_MPC, adaptive_gauss_kronrod, omega_gamma_h2};

/// Pre-registered CMB temperature (K) in `PREREG_DSW_addendum_G3.md` §2.4.
pub const T_CMB_K: f64 = 2.7255;
/// Pre-registered effective number of relativistic species.
pub const N_EFF: f64 = 3.044;
/// Pre-registered neutrino mass sum (eV), 1 massive + 2 massless species.
pub const SUM_MNU_EV: f64 = 0.06;
/// Boltzmann constant in eV/K (exact SI 2019).
const K_B_EV_PER_K: f64 = 8.617_333_262_145e-5;
/// `N_ini = -ln(1 + z_ini)` for scalar-field initialization (`z_ini = 100`).
pub fn n_ini_scalar() -> f64 {
    -(1.0 + Z_INI).ln()
}

/// Standard physical radiation & massive-neutrino parameters (`T_CMB = 2.7255 K`, `N_eff = 3.044`,
/// 1 massive neutrino of `0.06 eV` + 2 massless species).
#[derive(Debug, Clone, Copy)]
pub struct RadiationNu {
    pub w_gamma: f64,
    pub w_nu_ur: f64,
    pub w_nu1_ur: f64,
    pub y0: f64,
    pub w_nu_m0: f64,
}

/// 16-point Gauss–Legendre nodes & weights on `[-1, 1]` for exact Fermi–Dirac quadrature.
const GL16_X: [f64; 8] = [
    0.095_012_509_837_637_44,
    0.281_603_550_779_258_9,
    0.458_016_777_657_227_4,
    0.617_876_244_402_643_8,
    0.755_404_408_355_003,
    0.865_631_202_387_831_8,
    0.944_575_023_073_232_6,
    0.989_400_934_991_649_9,
];
const GL16_W: [f64; 8] = [
    0.189_450_610_455_068_5,
    0.182_603_415_044_923_58,
    0.169_156_519_395_002_54,
    0.149_595_988_816_576_73,
    0.124_628_971_255_533_88,
    0.095_158_511_682_492_78,
    0.062_253_523_938_647_89,
    0.027_152_459_411_754_095,
];

use std::sync::OnceLock;

/// Exact massive-neutrino energy density ratio
/// `rho_nu(a) / rho_{nu,massless}(a) = (120 / (7 pi^4)) * int_0^inf x^2 sqrt(x^2 + y^2) / (e^x + 1) dx`,
/// evaluated to `< 1e-12` relative accuracy across all `y >= 0`.
pub fn fermi_dirac_energy_ratio(y: f64) -> f64 {
    if y <= 0.0 {
        return 1.0;
    }
    const PANELS: [(f64, f64); 3] = [(0.0, 4.0), (4.0, 16.0), (16.0, 48.0)];
    let mut sum = 0.0_f64;
    for &(a, b) in &PANELS {
        let mid = 0.5 * (a + b);
        let half = 0.5 * (b - a);
        let mut psum = 0.0_f64;
        for j in 0..8 {
            let dx = half * GL16_X[j];
            let x1 = mid - dx;
            let x2 = mid + dx;
            let f1 = x1 * x1 * x1.hypot(y) / (x1.exp() + 1.0);
            let f2 = x2 * x2 * x2.hypot(y) / (x2.exp() + 1.0);
            psum += GL16_W[j] * (f1 + f2);
        }
        sum += half * psum;
    }
    let norm = 120.0 / (7.0 * std::f64::consts::PI.powi(4));
    sum * norm
}

const FD_TABLE_N: usize = 256;
const FD_U_MAX: f64 = 7.0; // covers y up to exp(7) - 1 ~ 1095 (y0 ~ 355 for 0.06 eV)

struct FdTable {
    du: f64,
    vals: Vec<f64>,
    derivs: Vec<f64>,
}

static FD_CACHE: OnceLock<FdTable> = OnceLock::new();

fn get_fd_table() -> &'static FdTable {
    FD_CACHE.get_or_init(|| {
        let du = FD_U_MAX / (FD_TABLE_N as f64);
        let mut vals = Vec::with_capacity(FD_TABLE_N + 1);
        for k in 0..=FD_TABLE_N {
            let u = (k as f64) * du;
            let y = u.exp_m1();
            vals.push(fermi_dirac_energy_ratio(y));
        }
        let mut derivs = vec![0.0_f64; FD_TABLE_N + 1];
        for k in 1..FD_TABLE_N {
            derivs[k] = (vals[k + 1] - vals[k - 1]) / (2.0 * du);
        }
        derivs[0] = (vals[1] - vals[0]) / du;
        derivs[FD_TABLE_N] = (vals[FD_TABLE_N] - vals[FD_TABLE_N - 1]) / du;
        FdTable { du, vals, derivs }
    })
}

/// Fast `< 1e-9` cubic-Hermite lookup of `(R(y), y * R'(y) / R(y))` (C^1-smooth everywhere,
/// zero inner-loop quadrature and zero finite-difference discontinuity).
#[inline]
pub fn fermi_dirac_ratio_and_dln_fast(y: f64) -> (f64, f64) {
    if y <= 0.0 {
        return (1.0, 0.0);
    }
    let u = y.ln_1p();
    if u >= FD_U_MAX {
        let r = fermi_dirac_energy_ratio(y);
        // Non-relativistic asymptotic limit: R(y) ~ c * y => y R'(y)/R(y) -> 1
        return (r, 1.0);
    }
    let tab = get_fd_table();
    let s = u / tab.du;
    let idx = (s.floor() as usize).min(FD_TABLE_N - 1);
    let t = s - (idx as f64);
    let t2 = t * t;
    let t3 = t2 * t;

    let v0 = tab.vals[idx];
    let v1 = tab.vals[idx + 1];
    let d0 = tab.du * tab.derivs[idx];
    let d1 = tab.du * tab.derivs[idx + 1];

    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    let r = h00 * v0 + h10 * d0 + h01 * v1 + h11 * d1;

    // dR/du = (1/du) * dR/dt
    let dh00 = 6.0 * t2 - 6.0 * t;
    let dh10 = 3.0 * t2 - 4.0 * t + 1.0;
    let dh01 = -6.0 * t2 + 6.0 * t;
    let dh11 = 3.0 * t2 - 2.0 * t;
    let dr_du = (dh00 * v0 + dh10 * d0 + dh01 * v1 + dh11 * d1) / tab.du;
    let y_dr_over_r = ((y / (1.0 + y)) * dr_du / r).clamp(0.0, 1.0);
    (r, y_dr_over_r)
}

/// Fast `< 1e-9` cubic-Hermite lookup of `fermi_dirac_energy_ratio(y)` (zero inner-loop quadrature).
#[inline]
pub fn fermi_dirac_energy_ratio_fast(y: f64) -> f64 {
    fermi_dirac_ratio_and_dln_fast(y).0
}

impl RadiationNu {
    /// Standard pre-registered configuration (`T_CMB = 2.7255 K`, `N_eff = 3.044`, `sum m_nu = 0.06 eV`).
    pub fn standard() -> Self {
        let w_gamma = omega_gamma_h2(T_CMB_K);
        let n_per = N_EFF / 3.0;
        let t_nu0_ev = K_B_EV_PER_K * T_CMB_K * (4.0_f64 / 11.0).cbrt() * n_per.powf(0.25);
        let y0 = SUM_MNU_EV / t_nu0_ev;
        let w_nu1_ur = w_gamma * (7.0 / 8.0) * (4.0_f64 / 11.0).powf(4.0 / 3.0) * n_per;
        let w_nu_ur = 2.0 * w_nu1_ur;
        let w_nu_m0 = w_nu1_ur * fermi_dirac_energy_ratio(y0);
        Self {
            w_gamma,
            w_nu_ur,
            w_nu1_ur,
            y0,
            w_nu_m0,
        }
    }

    /// Massive neutrino physical density `Omega_nu_m(a) * h^2`.
    #[inline]
    pub fn w_nu_massive_at(&self, a: f64) -> f64 {
        let inv_a4 = 1.0 / (a * a * a * a);
        self.w_nu1_ur * fermi_dirac_energy_ratio_fast(a * self.y0) * inv_a4
    }

    /// Massive neutrino `(Omega_nu_m(a) * h^2, 1 + w_nu(a))` from exact C^1-smooth Hermite derivative.
    #[inline]
    pub fn w_nu_massive_and_1pw_at(&self, a: f64) -> (f64, f64) {
        let inv_a4 = 1.0 / (a * a * a * a);
        let (r, y_dlnr) = fermi_dirac_ratio_and_dln_fast(a * self.y0);
        let w_nu_m = self.w_nu1_ur * r * inv_a4;
        // d ln rho_nu / d ln a = -4 + y R'(y)/R(y) = -3 (1 + w_nu)
        let one_plus_w = ((4.0 - y_dlnr) / 3.0).clamp(1.0, 4.0 / 3.0);
        (w_nu_m, one_plus_w)
    }
}

/// Profiled background nuisance parameters (`PREREG_DSW_addendum_G3.md` §2.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CosmoNuisance {
    /// Total matter density fraction today `Omega_m0 = (omega_bc + omega_nu) / h^2`.
    pub omega_m0: f64,
    /// Dimensionless Hubble constant `h = H0 / (100 km/s/Mpc)`.
    pub h: f64,
    /// Physical baryon density `omega_b = Omega_b h^2`.
    pub omega_b: f64,
}

impl CosmoNuisance {
    /// Check hard physical nuisance box.
    pub fn validate(&self, rad: &RadiationNu) -> Result<(f64, f64), String> {
        if !(self.omega_m0.is_finite() && self.h.is_finite() && self.omega_b.is_finite()) {
            return Err("non-finite cosmological nuisance parameter".into());
        }
        if !(0.05..=0.90).contains(&self.omega_m0) {
            return Err(format!("omega_m0={} outside [0.05, 0.90]", self.omega_m0));
        }
        if !(0.35..=1.10).contains(&self.h) {
            return Err(format!("h={} outside [0.35, 1.10]", self.h));
        }
        if !(0.005..=0.050).contains(&self.omega_b) {
            return Err(format!("omega_b={} outside [0.005, 0.050]", self.omega_b));
        }
        let wm = self.omega_m0 * self.h * self.h;
        let wbc = wm - rad.w_nu_m0;
        let wc = wbc - self.omega_b;
        if wc <= 0.01 {
            return Err(format!("non-physical omega_c={wc} <= 0.01"));
        }
        let w_de0 = self.h * self.h - wm - rad.w_gamma - rad.w_nu_ur;
        if w_de0 <= 0.02 * self.h * self.h {
            return Err(format!("non-positive dark energy density w_de0={w_de0}"));
        }
        Ok((wbc, w_de0))
    }
}

/// All five pre-registered Volet A dark-energy models with exact hard bounds from
/// `PREREG_DSW_addendum_G3.md` §2.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DarkEnergyModel {
    /// `M0`: flat Lambda-CDM (`w = -1` exactly), 0 extra parameters.
    M0Lambda,
    /// `M0'`: displaced quadratic trough `V(psi) = V0 + (1/2) m_ref^2 psi^2`, `m_ref = sqrt(3) H0`,
    /// 1 extra parameter `psi_i in [0.0, 1.0] M_4`.
    M0pTrough { psi_i: f64 },
    /// `M1`: canonical 3-term edge quintessence (`lam_s = sqrt(2/15)`),
    /// 2 extra parameters `log10_delta in [-6.0, -1.0]`, `phi_i in [-0.30, 1.20] M_4`.
    M1Edge { log10_delta: f64, phi_i: f64 },
    /// `M_thaw`: quadratic hilltop `V(psi) = V0 (1 - 0.5 k^2 psi^2)`,
    /// 2 extra parameters `k in [0.1, 3.0]`, `psi_i_k = psi_i * k in [0.0, 0.95)`.
    MThawHilltop { k: f64, psi_i_k: f64 },
    /// `CPL`: `w(a) = w0 + wa (1 - a)`,
    /// 2 extra parameters `w0 in [-3.0, 1.0]`, `wa in [-3.0, 2.0]`, `w0 + wa < 0`.
    Cpl { w0: f64, wa: f64 },
}

impl DarkEnergyModel {
    /// Validate hard parameter box from `PREREG_DSW_addendum_G3.md` §2.
    pub fn validate(&self) -> Result<(), String> {
        match *self {
            DarkEnergyModel::M0Lambda => Ok(()),
            DarkEnergyModel::M0pTrough { psi_i } => {
                if !psi_i.is_finite() || !(0.0..=1.0).contains(&psi_i) {
                    return Err(format!("M0' psi_i={psi_i} outside [0.0, 1.0]"));
                }
                Ok(())
            }
            DarkEnergyModel::M1Edge { log10_delta, phi_i } => {
                if !(log10_delta.is_finite() && phi_i.is_finite()) {
                    return Err("non-finite M1 parameters".into());
                }
                if !(-6.0..=-1.0).contains(&log10_delta) {
                    return Err(format!("M1 log10_delta={log10_delta} outside [-6, -1]"));
                }
                if !(-0.30..=1.20).contains(&phi_i) {
                    return Err(format!("M1 phi_i={phi_i} outside [-0.30, 1.20]"));
                }
                Ok(())
            }
            DarkEnergyModel::MThawHilltop { k, psi_i_k } => {
                if !(k.is_finite() && psi_i_k.is_finite()) {
                    return Err("non-finite M_thaw parameters".into());
                }
                if !(0.1..=3.0).contains(&k) {
                    return Err(format!("M_thaw k={k} outside [0.1, 3.0]"));
                }
                if !(0.0..=0.95).contains(&psi_i_k) || psi_i_k >= 0.95 {
                    return Err(format!("M_thaw psi_i*k={psi_i_k} outside [0, 0.95)"));
                }
                Ok(())
            }
            DarkEnergyModel::Cpl { w0, wa } => {
                if !(w0.is_finite() && wa.is_finite()) {
                    return Err("non-finite CPL parameters".into());
                }
                if !(-3.0..=1.0).contains(&w0) {
                    return Err(format!("CPL w0={w0} outside [-3.0, 1.0]"));
                }
                if !(-3.0..=2.0).contains(&wa) {
                    return Err(format!("CPL wa={wa} outside [-3.0, 2.0]"));
                }
                if w0 + wa >= -1e-6 {
                    return Err(format!("CPL violates w0 + wa < 0 ({} + {})", w0, wa));
                }
                Ok(())
            }
        }
    }
}

/// Number of uniform `N = ln(a)` grid intervals on `[N_ini, 0]` for scalar-field Hermite table.
const SCALAR_GRID_STEPS: usize = 24;

/// Precomputed dark-energy density history `Omega_DE(a) * h^2` for fast `E(z)` evaluation.
#[derive(Debug, Clone)]
enum DeHistory {
    Constant(f64),
    Cpl {
        w_de0: f64,
        w0: f64,
        wa: f64,
    },
    /// Cubic-Hermite table of `Omega_DE(N) * h^2` and its derivative `d(w_de)/dN`
    /// on uniform grid `N_k = n_ini + k * dn`, `k = 0..=SCALAR_GRID_STEPS`.
    ScalarTable {
        n_ini: f64,
        dn: f64,
        w_de_vals: Vec<f64>,
        w_de_derivs: Vec<f64>,
    },
}

impl DeHistory {
    #[inline]
    fn w_de_at_a(&self, a: f64) -> f64 {
        match self {
            DeHistory::Constant(v) => *v,
            DeHistory::Cpl { w_de0, w0, wa } => {
                w_de0 * a.powf(-3.0 * (1.0 + w0 + wa)) * (-3.0 * wa * (1.0 - a)).exp()
            }
            DeHistory::ScalarTable {
                n_ini,
                dn,
                w_de_vals,
                w_de_derivs,
            } => {
                let n = a.ln();
                if n <= *n_ini {
                    return w_de_vals[0];
                }
                if n >= 0.0 {
                    return w_de_vals[SCALAR_GRID_STEPS];
                }
                let u = (n - n_ini) / dn;
                let idx = (u.floor() as usize).min(SCALAR_GRID_STEPS - 1);
                let t = u - (idx as f64);
                let t2 = t * t;
                let t3 = t2 * t;
                let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                let h10 = t3 - 2.0 * t2 + t;
                let h01 = -2.0 * t3 + 3.0 * t2;
                let h11 = t3 - t2;
                h00 * w_de_vals[idx]
                    + h10 * dn * w_de_derivs[idx]
                    + h01 * w_de_vals[idx + 1]
                    + h11 * dn * w_de_derivs[idx + 1]
            }
        }
    }
}

/// Complete flat FLRW background ready for BAO, SNe Ia, and CMB distance evaluation.
#[derive(Debug, Clone)]
pub struct FlatBackground {
    pub nuisance: CosmoNuisance,
    pub rad: RadiationNu,
    pub wbc: f64,
    pub model: DarkEnergyModel,
    de: DeHistory,
}

impl FlatBackground {
    /// Construct and validate the flat background (shooting scalar-field ODE via CVODE BDF when needed).
    pub fn build(
        nuisance: CosmoNuisance,
        model: DarkEnergyModel,
        rad: RadiationNu,
    ) -> Result<Self, String> {
        let (wbc, w_de0) = nuisance.validate(&rad)?;
        model.validate()?;

        let de = match model {
            DarkEnergyModel::M0Lambda => DeHistory::Constant(w_de0),
            DarkEnergyModel::Cpl { w0, wa } => DeHistory::Cpl { w_de0, w0, wa },
            DarkEnergyModel::M0pTrough { psi_i } => {
                if psi_i == 0.0 {
                    DeHistory::Constant(w_de0)
                } else {
                    solve_scalar_background_additive(&nuisance, wbc, &rad, 3.0_f64.sqrt(), psi_i)?
                }
            }
            DarkEnergyModel::M1Edge { log10_delta, phi_i } => {
                let delta = 10.0_f64.powf(log10_delta);
                solve_scalar_background_multiplicative(
                    &nuisance,
                    wbc,
                    &rad,
                    move |p| {
                        let (f, d, _, _) = m1_shape(p, delta, LAM_S);
                        (f, d)
                    },
                    phi_i,
                    false,
                )?
            }
            DarkEnergyModel::MThawHilltop { k, psi_i_k } => {
                if psi_i_k == 0.0 {
                    DeHistory::Constant(w_de0)
                } else {
                    let psi_i = psi_i_k / k;
                    solve_scalar_background_multiplicative(
                        &nuisance,
                        wbc,
                        &rad,
                        move |p| {
                            let f = 1.0 - 0.5 * (k * p) * (k * p);
                            if f <= 0.0 {
                                (-1.0, 0.0)
                            } else {
                                (f, -(k * k * p) / f)
                            }
                        },
                        psi_i,
                        true,
                    )?
                }
            }
        };

        Ok(Self {
            nuisance,
            rad,
            wbc,
            model,
            de,
        })
    }

    /// Physical `(H(a) / 100 km/s/Mpc)^2 = E^2(a) * h^2`.
    #[inline]
    pub fn h100_sq_at_a(&self, a: f64) -> f64 {
        let inv_a3 = 1.0 / (a * a * a);
        let inv_a4 = inv_a3 / a;
        let w_rad = (self.rad.w_gamma + self.rad.w_nu_ur) * inv_a4;
        let w_nu_m = self.rad.w_nu_massive_at(a);
        let w_m = self.wbc * inv_a3;
        let w_de = self.de.w_de_at_a(a);
        w_rad + w_nu_m + w_m + w_de
    }

    /// Dimensionless Hubble rate `E(z) = H(z) / H0`.
    #[inline]
    pub fn e_of_z(&self, z: f64) -> f64 {
        let a = 1.0 / (1.0 + z);
        (self.h100_sq_at_a(a) / (self.nuisance.h * self.nuisance.h)).sqrt()
    }

    /// `H(z) / (100 km/s/Mpc)`.
    #[inline]
    pub fn h100_of_z(&self, z: f64) -> f64 {
        let a = 1.0 / (1.0 + z);
        self.h100_sq_at_a(a).sqrt()
    }

    /// Comoving transverse distance `D_M(z)` in Mpc (flat: `D_M = D_C = (c/100) int_0^z dz' / h100(z')`).
    pub fn comoving_distance_mpc(&self, z: f64) -> f64 {
        if z <= 0.0 {
            return 0.0;
        }
        HUBBLE_DISTANCE_H1_MPC * self.integrate_inv_h100(0.0, z)
    }

    fn integrate_inv_h100(&self, z0: f64, z1: f64) -> f64 {
        if z1 <= z0 {
            return 0.0;
        }
        let integrand = |zz: f64| 1.0 / self.h100_of_z(zz);
        let splits = [5.0_f64, 50.0_f64];
        let mut a = z0;
        let mut total = 0.0;
        for &s in &splits {
            if a < s && s < z1 {
                total += adaptive_gauss_kronrod(&integrand, a, s, 1e-12);
                a = s;
            }
        }
        total + adaptive_gauss_kronrod(&integrand, a, z1, 1e-12)
    }

    /// Evaluate `D_M(z)` in Mpc at multiple redshifts in a single sorted cumulative pass
    /// (exact same `adaptive_gauss_kronrod` accuracy, ~15x faster for SN/BAO vectors).
    pub fn comoving_distances_batch(&self, zs: &[f64]) -> Vec<f64> {
        let mut order: Vec<(usize, f64)> = zs.iter().copied().enumerate().collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut out = vec![0.0_f64; zs.len()];
        let mut z_prev = 0.0_f64;
        let mut acc = 0.0_f64;
        for (idx, z) in order {
            if z > z_prev {
                acc += self.integrate_inv_h100(z_prev, z);
                z_prev = z;
            }
            out[idx] = if z <= 0.0 {
                0.0
            } else {
                HUBBLE_DISTANCE_H1_MPC * acc
            };
        }
        out
    }

    /// Hubble distance `D_H(z) = c / H(z)` in Mpc.
    #[inline]
    pub fn hubble_distance_mpc(&self, z: f64) -> f64 {
        (C_KM_S / 100.0) / self.h100_of_z(z)
    }

    /// Spherically averaged BAO distance `D_V(z) = (z D_M^2 D_H)^(1/3)` in Mpc.
    #[inline]
    pub fn dv_mpc(&self, z: f64) -> f64 {
        let dm = self.comoving_distance_mpc(z);
        let dh = self.hubble_distance_mpc(z);
        (z * dm * dm * dh).cbrt()
    }

    /// Luminosity distance `D_L(z_cmb, z_hel) = (1 + z_hel) D_M(z_cmb)` in Mpc and
    /// distance modulus `mu = 5 log10(D_L / Mpc) + 25`.
    #[inline]
    pub fn distance_modulus(&self, z_cmb: f64, z_hel: f64) -> f64 {
        let dl_mpc = (1.0 + z_hel) * self.comoving_distance_mpc(z_cmb);
        5.0 * dl_mpc.log10() + 25.0
    }
}

/// Non-DE background fraction `Omega_bg(N)` and its effective `1.5 * (Omega_bg + p_bg)`
/// (C^1-smooth everywhere via Hermite neutrino derivative; zero finite-difference discontinuity).
#[inline]
fn bg_omega_and_pressure_term(n: f64, h2: f64, wbc: f64, rad: &RadiationNu) -> (f64, f64) {
    let a = n.exp();
    let inv_a3 = 1.0 / (a * a * a);
    let inv_a4 = inv_a3 / a;
    let om_rad = (rad.w_gamma + rad.w_nu_ur) * inv_a4 / h2;
    let om_m = wbc * inv_a3 / h2;
    let (w_nu_m, w_nu_1p) = rad.w_nu_massive_and_1pw_at(a);
    let om_nu = w_nu_m / h2;
    let om_tot = om_rad + om_m + om_nu;
    let three_halves_rho_plus_p = 1.5 * om_m + 2.0 * om_rad + 1.5 * w_nu_1p * om_nu;
    (om_tot, three_halves_rho_plus_p)
}

/// Shoot multiplicative scalar potential `V(phi) = V0 * f(phi)` via CVODE BDF and build Hermite table.
fn solve_scalar_background_multiplicative<F>(
    nuisance: &CosmoNuisance,
    wbc: f64,
    rad: &RadiationNu,
    pot: F,
    phi_i: f64,
    guard_positive_f: bool,
) -> Result<DeHistory, String>
where
    F: Fn(f64) -> (f64, f64) + Copy + Send + Sync,
{
    let h2 = nuisance.h * nuisance.h;
    let n_ini = n_ini_scalar();
    let rad_c = *rad;
    let (f_ini, _) = pot(phi_i);
    if !f_ini.is_finite() || f_ini <= 0.0 {
        return Err("non-positive initial potential".into());
    }

    let eval_end = |v0_tilde: f64| -> Result<(f64, f64), String> {
        let rhs = move |n: f64, y: &[f64], ydot: &mut [f64]| -> Result<(), String> {
            let (phi, x) = (y[0], y[1]);
            let (f, dlnv) = pot(phi);
            if !f.is_finite() || f <= 0.0 || x * x >= 5.999999 {
                return Err("potential or kinetic bound violated".into());
            }
            let vt = v0_tilde * f;
            let (om_bg, rho_p) = bg_omega_and_pressure_term(n, h2, wbc, &rad_c);
            let e2 = (om_bg + vt) / (1.0 - x * x / 6.0);
            if !e2.is_finite() || e2 <= 0.0 {
                return Err("non-positive E^2".into());
            }
            ydot[0] = x;
            ydot[1] = -(3.0 - 0.5 * x * x - rho_p / e2) * x - 3.0 * (vt / e2) * dlnv;
            Ok(())
        };
        let mut cv = Cvode::builder(Method::Bdf)
            .rtol(1e-8)
            .atol(1e-10)
            .max_steps(2_000)
            .build(rhs, n_ini, SerialVector::from_slice(&[phi_i, 0.0]))
            .map_err(|e| format!("CVODE init: {e:?}"))?;
        let (_, y0) = cv
            .solve(0.0, Task::Normal)
            .map_err(|e| format!("CVODE solve: {e:?}"))?;
        let (f0, _) = pot(y0[0]);
        if !f0.is_finite() || f0 <= 0.0 {
            return Err("potential <= 0 at z=0".into());
        }
        let (om_bg0, _) = bg_omega_and_pressure_term(0.0, h2, wbc, &rad_c);
        let e2_0 = (om_bg0 + v0_tilde * f0) / (1.0 - y0[1] * y0[1] / 6.0);
        if !e2_0.is_finite() {
            return Err("non-finite E^2(0)".into());
        }
        Ok((e2_0 - 1.0, f0))
    };

    let guess = ((1.0 - nuisance.omega_m0) / f_ini).max(1e-4);

    // Fast secant-first path: converges in 3–4 CVODE solves on smooth interior points.
    let mut v0_solved: Option<f64> = None;
    if let Ok((r0, f0)) = eval_end(guess) {
        if r0.abs() < 1e-9 {
            v0_solved = Some(guess);
        } else {
            let mut v_prev = guess;
            let mut r_prev = r0;
            let mut v_cur = (guess - r0 / f0.max(1e-6)).max(1e-8);
            for _ in 0..7 {
                let Ok((r_cur, _)) = eval_end(v_cur) else {
                    break;
                };
                if r_cur.abs() < 1e-9 {
                    v0_solved = Some(v_cur);
                    break;
                }
                let denom = r_cur - r_prev;
                if denom.abs() < 1e-15 {
                    break;
                }
                let step = r_cur * (v_cur - v_prev) / denom;
                let v_next = v_cur - step;
                if !v_next.is_finite() || v_next <= 0.0 || v_next > 1e4 * guess {
                    break;
                }
                v_prev = v_cur;
                r_prev = r_cur;
                v_cur = v_next;
            }
        }
    }

    let v0_star = if let Some(v) = v0_solved {
        v
    } else {
        // Robust bracket + Brent fallback (handles near-singular hilltop edges safely).
        let mut lo = (0.5 * guess).max(1e-7);
        let mut hi = (2.0 * guess).max(0.5);

        let mut r_lo_opt = eval_end(lo).map(|x| x.0).ok();
        for _ in 0..14 {
            if let Some(r) = r_lo_opt {
                if r < 0.0 {
                    break;
                }
                hi = lo;
            } else if guard_positive_f {
                hi = lo;
            }
            lo *= 0.25;
            r_lo_opt = eval_end(lo).map(|x| x.0).ok();
        }
        let Some(r_lo) = r_lo_opt else {
            return Err("failed to find valid lower V0 bracket".into());
        };
        if r_lo >= 0.0 {
            return Err("failed to bracket negative lower V0".into());
        }

        let mut r_hi_opt = eval_end(hi).map(|x| x.0).ok();
        if guard_positive_f {
            for _ in 0..10 {
                match r_hi_opt {
                    Some(r) if r > 0.0 => break,
                    Some(_) => {
                        lo = hi;
                        hi *= 2.0;
                        r_hi_opt = eval_end(hi).map(|x| x.0).ok();
                    }
                    None => break,
                }
            }
            if r_hi_opt.is_none() {
                let mut a = lo;
                let mut b = hi;
                for _ in 0..14 {
                    let mid = 0.5 * (a + b);
                    match eval_end(mid) {
                        Ok((r, _)) if r > 0.0 => {
                            hi = mid;
                            r_hi_opt = Some(r);
                            break;
                        }
                        Ok(_) => a = mid,
                        Err(_) => b = mid,
                    }
                }
            }
        } else {
            for _ in 0..14 {
                if let Some(r) = r_hi_opt {
                    if r > 0.0 {
                        break;
                    }
                    lo = hi;
                }
                hi *= 2.5;
                r_hi_opt = eval_end(hi).map(|x| x.0).ok();
            }
        }
        let Some(r_hi) = r_hi_opt else {
            return Err("potential crosses zero before achieving flat closure".into());
        };
        if !(r_hi.is_finite() && r_hi > 0.0) {
            return Err("failed to bracket flat closure V0".into());
        }

        brentq(
            |v| eval_end(v).map(|x| x.0).unwrap_or(f64::NAN),
            lo,
            hi,
            1e-9,
            1e-9,
            50,
        )?
    };

    // Final pass recording Hermite table on uniform N grid
    let rhs = move |n: f64, y: &[f64], ydot: &mut [f64]| -> Result<(), String> {
        let (phi, x) = (y[0], y[1]);
        let (f, dlnv) = pot(phi);
        if !f.is_finite() || f <= 0.0 || x * x >= 5.999999 {
            return Err("bound violated".into());
        }
        let vt = v0_star * f;
        let (om_bg, rho_p) = bg_omega_and_pressure_term(n, h2, wbc, &rad_c);
        let e2 = (om_bg + vt) / (1.0 - x * x / 6.0);
        ydot[0] = x;
        ydot[1] = -(3.0 - 0.5 * x * x - rho_p / e2) * x - 3.0 * (vt / e2) * dlnv;
        Ok(())
    };
    let mut cv = Cvode::builder(Method::Bdf)
        .rtol(1e-8)
        .atol(1e-10)
        .max_steps(2_000)
        .build(rhs, n_ini, SerialVector::from_slice(&[phi_i, 0.0]))
        .map_err(|e| format!("CVODE final init: {e:?}"))?;

    let dn = -n_ini / (SCALAR_GRID_STEPS as f64);
    let mut w_de_vals = Vec::with_capacity(SCALAR_GRID_STEPS + 1);
    let mut w_de_derivs = Vec::with_capacity(SCALAR_GRID_STEPS + 1);

    for k in 0..=SCALAR_GRID_STEPS {
        let n_k = if k == SCALAR_GRID_STEPS {
            0.0
        } else {
            n_ini + (k as f64) * dn
        };
        let (phi, x) = if k == 0 {
            (phi_i, 0.0)
        } else {
            let (_, y) = cv
                .solve(n_k, Task::Normal)
                .map_err(|e| format!("CVODE table step {k}: {e:?}"))?;
            (y[0], y[1])
        };
        let (f, _) = pot(phi);
        if !f.is_finite() || f <= 0.0 {
            return Err("potential non-positive on table".into());
        }
        let vt = v0_star * f;
        let (om_bg, _) = bg_omega_and_pressure_term(n_k, h2, wbc, &rad_c);
        let e2 = (om_bg + vt) / (1.0 - x * x / 6.0);
        let k_en = (x * x / 6.0) * e2;
        let om_de = k_en + vt;
        // Continuity equation: d(rho_DE)/dN = -3 (rho_DE + p_DE) = -6 K_en
        w_de_vals.push(om_de * h2);
        w_de_derivs.push(-6.0 * k_en * h2);
    }

    Ok(DeHistory::ScalarTable {
        n_ini,
        dn,
        w_de_vals,
        w_de_derivs,
    })
}

/// Shoot additive quadratic trough `V(psi) = V0 + 0.5 m^2 psi^2` via CVODE BDF.
fn solve_scalar_background_additive(
    nuisance: &CosmoNuisance,
    wbc: f64,
    rad: &RadiationNu,
    m_over_h0: f64,
    psi_i: f64,
) -> Result<DeHistory, String> {
    let h2 = nuisance.h * nuisance.h;
    let n_ini = n_ini_scalar();
    let rad_c = *rad;
    let c_m = (m_over_h0 * m_over_h0) / 3.0;

    let eval_end = |v0_tilde: f64| -> Result<f64, String> {
        let rhs = move |n: f64, y: &[f64], ydot: &mut [f64]| -> Result<(), String> {
            let (psi, x) = (y[0], y[1]);
            if x * x >= 5.999999 {
                return Err("kinetic bound".into());
            }
            let vt = v0_tilde + 0.5 * c_m * psi * psi;
            let dvt = c_m * psi;
            let (om_bg, rho_p) = bg_omega_and_pressure_term(n, h2, wbc, &rad_c);
            let e2 = (om_bg + vt) / (1.0 - x * x / 6.0);
            if !e2.is_finite() || e2 <= 0.0 {
                return Err("non-positive E^2".into());
            }
            ydot[0] = x;
            ydot[1] = -(3.0 - 0.5 * x * x - rho_p / e2) * x - 3.0 * dvt / e2;
            Ok(())
        };
        let mut cv = Cvode::builder(Method::Bdf)
            .rtol(1e-8)
            .atol(1e-10)
            .max_steps(2_000)
            .build(rhs, n_ini, SerialVector::from_slice(&[psi_i, 0.0]))
            .map_err(|e| format!("CVODE add init: {e:?}"))?;
        let (_, y0) = cv
            .solve(0.0, Task::Normal)
            .map_err(|e| format!("CVODE add solve: {e:?}"))?;
        let vt0 = v0_tilde + 0.5 * c_m * y0[0] * y0[0];
        let (om_bg0, _) = bg_omega_and_pressure_term(0.0, h2, wbc, &rad_c);
        let e2_0 = (om_bg0 + vt0) / (1.0 - y0[1] * y0[1] / 6.0);
        Ok(e2_0 - 1.0)
    };

    // Fast secant-first path (`d(E^2(0))/dV0 ~ 1.0`, converges in 3–4 solves).
    let guess = (1.0 - nuisance.omega_m0 - 0.35 * c_m * psi_i * psi_i).max(1e-4);
    let mut v0_solved: Option<f64> = None;
    if let Ok(r0) = eval_end(guess) {
        if r0.abs() < 1e-9 {
            v0_solved = Some(guess);
        } else {
            let mut v_prev = guess;
            let mut r_prev = r0;
            let mut v_cur = (guess - r0).max(0.0);
            if (v_cur - v_prev).abs() > 1e-12 {
                for _ in 0..7 {
                    let Ok(r_cur) = eval_end(v_cur) else {
                        break;
                    };
                    if r_cur.abs() < 1e-9 {
                        v0_solved = Some(v_cur);
                        break;
                    }
                    let denom = r_cur - r_prev;
                    if denom.abs() < 1e-15 {
                        break;
                    }
                    let v_next = v_cur - r_cur * (v_cur - v_prev) / denom;
                    if !v_next.is_finite() || v_next < 0.0 || v_next > 1e3 {
                        break;
                    }
                    v_prev = v_cur;
                    r_prev = r_cur;
                    v_cur = v_next;
                }
            }
        }
    }

    let v0_star = if let Some(v) = v0_solved {
        v
    } else {
        if eval_end(0.0)? > 0.0 {
            return Err(format!(
                "M0' overcloses flat universe at V0=0 for psi_i={psi_i}"
            ));
        }
        let lo = 0.0;
        let mut hi = (1.5 * (1.0 - nuisance.omega_m0)).max(0.5);
        while eval_end(hi)? < 0.0 {
            hi *= 2.0;
            if hi > 1e3 {
                return Err("M0' upper bracket failed".into());
            }
        }
        brentq(|v| eval_end(v).unwrap_or(f64::NAN), lo, hi, 1e-9, 1e-9, 50)?
    };

    let rhs = move |n: f64, y: &[f64], ydot: &mut [f64]| -> Result<(), String> {
        let (psi, x) = (y[0], y[1]);
        let vt = v0_star + 0.5 * c_m * psi * psi;
        let dvt = c_m * psi;
        let (om_bg, rho_p) = bg_omega_and_pressure_term(n, h2, wbc, &rad_c);
        let e2 = (om_bg + vt) / (1.0 - x * x / 6.0);
        ydot[0] = x;
        ydot[1] = -(3.0 - 0.5 * x * x - rho_p / e2) * x - 3.0 * dvt / e2;
        Ok(())
    };
    let mut cv = Cvode::builder(Method::Bdf)
        .rtol(1e-8)
        .atol(1e-10)
        .max_steps(2_000)
        .build(rhs, n_ini, SerialVector::from_slice(&[psi_i, 0.0]))
        .map_err(|e| format!("CVODE add final: {e:?}"))?;

    let dn = -n_ini / (SCALAR_GRID_STEPS as f64);
    let mut w_de_vals = Vec::with_capacity(SCALAR_GRID_STEPS + 1);
    let mut w_de_derivs = Vec::with_capacity(SCALAR_GRID_STEPS + 1);
    for k in 0..=SCALAR_GRID_STEPS {
        let n_k = if k == SCALAR_GRID_STEPS {
            0.0
        } else {
            n_ini + (k as f64) * dn
        };
        let (psi, x) = if k == 0 {
            (psi_i, 0.0)
        } else {
            let (_, y) = cv
                .solve(n_k, Task::Normal)
                .map_err(|e| format!("CVODE add table {k}: {e:?}"))?;
            (y[0], y[1])
        };
        let vt = v0_star + 0.5 * c_m * psi * psi;
        let (om_bg, _) = bg_omega_and_pressure_term(n_k, h2, wbc, &rad_c);
        let e2 = (om_bg + vt) / (1.0 - x * x / 6.0);
        let k_en = (x * x / 6.0) * e2;
        w_de_vals.push((k_en + vt) * h2);
        w_de_derivs.push(-6.0 * k_en * h2);
    }

    Ok(DeHistory::ScalarTable {
        n_ini,
        dn,
        w_de_vals,
        w_de_derivs,
    })
}
