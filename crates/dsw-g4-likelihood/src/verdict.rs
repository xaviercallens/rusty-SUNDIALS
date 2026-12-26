//! Exact Volet A pre-registered verdict classifier matching `prereg/thresholds.json`
//! and `prereg/PREREG_DSW_addendum_G3.md` §2.4.
//!
//! Enforces:
//! - 1-dof diagnostic thresholds `9.00` (3sigma) / `25.00` (5sigma) for `A0'`
//! - 2-dof decision thresholds `11.83` (3sigma) / `28.74` (5sigma) for `A1..A5`
//! - Strict 3-catalog rule: every inequality must hold separately on all 3 SN catalogs
//! - Priority & mutual exclusion: `A2` strictly excludes `A3` and neutralizes `A4`

/// Conventional chi^2 thresholds from `prereg/thresholds.json` (`prereg-dsw-v1`).
pub const CHI2_1DOF_3SIGMA: f64 = 9.00;
pub const CHI2_1DOF_5SIGMA: f64 = 25.00;
pub const CHI2_2DOF_3SIGMA: f64 = 11.83;
pub const CHI2_2DOF_5SIGMA: f64 = 28.74;
pub const A3_MAX_EXCESS_OVER_MTHAW: f64 = 2.0;
pub const A4_GEOMETRY_GAIN_MIN: f64 = 4.0;

/// Profiled minimum chi^2 values for one data combination (e.g. BAO + CMB + one SN catalog).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelChi2Set {
    pub m0: f64,
    pub m0p: f64,
    pub m1: f64,
    pub m_thaw: f64,
    pub cpl: f64,
}

/// Informational status of `A0'` (1-dof displaced trough diagnostic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum A0pDiagnostic {
    None,
    WeakHint3Sigma,
    StrongSignal5Sigma,
}

/// Complete Volet A pre-registered verdict across 3 SN catalogs + no-SN combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoletAVerdict {
    /// `A0'`: informational 1-dof diagnostic (never refutes P1, never replaces A1/A2).
    pub a0p: A0pDiagnostic,
    /// `A1`: trough refuted (all 3 SN catalogs >= 28.74 AND no-SN >= 11.83).
    pub a1_trough_refuted: bool,
    /// `A2`: canonical edge refuted (`chi2(M1) - chi2(CPL) >= 28.74` on all 3 SN catalogs).
    pub a2_edge_refuted: bool,
    /// `A3`: edge weakly supported (all 3 SN catalogs `M0 - M1 >= 11.83` AND `M1 - M_thaw <= 2` AND `!A2`).
    pub a3_edge_supported: bool,
    /// `A4`: geometric gain over generic hilltop (all 3 SN catalogs `M_thaw - M1 >= 4` AND `!A2`).
    pub a4_geometry_gain: bool,
    /// `A5`: inconclusive (none of `A1..A4` triggered).
    pub a5_inconclusive: bool,
}

impl VoletAVerdict {
    /// Classify Volet A according to `prereg/PREREG_DSW.md` §2 and `PREREG_DSW_addendum_G3.md` §2.4.
    pub fn classify(sn_catalogs: &[ModelChi2Set; 3], no_sn: &ModelChi2Set) -> Self {
        let a0p_5s = sn_catalogs
            .iter()
            .all(|s| (s.m0 - s.m0p) >= CHI2_1DOF_5SIGMA);
        let a0p_3s = sn_catalogs
            .iter()
            .all(|s| (s.m0 - s.m0p) >= CHI2_1DOF_3SIGMA);
        let a0p = if a0p_5s {
            A0pDiagnostic::StrongSignal5Sigma
        } else if a0p_3s {
            A0pDiagnostic::WeakHint3Sigma
        } else {
            A0pDiagnostic::None
        };

        // A1: chi2(M0) - min(chi2(M1), chi2(M_thaw)) >= 28.74 on ALL 3 SN catalogs AND >= 11.83 no-SN
        let a1_sn = sn_catalogs
            .iter()
            .all(|s| (s.m0 - s.m1.min(s.m_thaw)) >= CHI2_2DOF_5SIGMA);
        let a1_nosn = (no_sn.m0 - no_sn.m1.min(no_sn.m_thaw)) >= CHI2_2DOF_3SIGMA;
        let a1_trough_refuted = a1_sn && a1_nosn;

        // A2: chi2(M1) - chi2(CPL) >= 28.74 on ALL 3 SN catalogs
        let a2_edge_refuted = sn_catalogs
            .iter()
            .all(|s| (s.m1 - s.cpl) >= CHI2_2DOF_5SIGMA);

        // Priority rule: A2 strictly excludes A3 and neutralizes A4
        let a3_edge_supported = !a2_edge_refuted
            && sn_catalogs.iter().all(|s| {
                (s.m0 - s.m1) >= CHI2_2DOF_3SIGMA && (s.m1 - s.m_thaw) <= A3_MAX_EXCESS_OVER_MTHAW
            });

        let a4_geometry_gain = !a2_edge_refuted
            && sn_catalogs
                .iter()
                .all(|s| (s.m_thaw - s.m1) >= A4_GEOMETRY_GAIN_MIN);

        let a5_inconclusive =
            !(a1_trough_refuted || a2_edge_refuted || a3_edge_supported || a4_geometry_gain);

        Self {
            a0p,
            a1_trough_refuted,
            a2_edge_refuted,
            a3_edge_supported,
            a4_geometry_gain,
            a5_inconclusive,
        }
    }

    /// Canonical summary label for reporting.
    pub fn primary_label(&self) -> String {
        if self.a5_inconclusive {
            return "A5".to_string();
        }
        let mut tags = Vec::new();
        if self.a1_trough_refuted {
            tags.push("A1");
        }
        if self.a2_edge_refuted {
            tags.push("A2");
        }
        if self.a3_edge_supported {
            tags.push("A3");
        }
        if self.a4_geometry_gain {
            tags.push("A4");
        }
        tags.join("+")
    }
}
