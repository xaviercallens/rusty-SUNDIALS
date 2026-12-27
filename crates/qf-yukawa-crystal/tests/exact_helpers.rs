use qf_yukawa_crystal::exact::{cell_area, yukawa};

#[test]
fn test_yukawa_unscreened() {
    let r = 2.0_f64;
    assert!((yukawa(0.0_f64, r) - 1.0 / r).abs() < 1e-12);
}

#[test]
fn test_yukawa_screened() {
    let kappa = 1.0_f64;
    let r = 1.0_f64;
    assert!((yukawa(kappa, r) - (-kappa * r).exp()).abs() < 1e-12);
}

#[test]
fn test_yukawa_monotonicity() {
    let kappa = 0.5_f64;
    assert!(yukawa(kappa, 1.0_f64) > yukawa(kappa, 2.0_f64));
    assert!(yukawa(0.5_f64, 1.0_f64) > yukawa(1.0_f64, 1.0_f64));
}

#[test]
fn test_cell_area_unit_square() {
    let basis = [[1.0_f64, 0.0_f64], [0.0_f64, 1.0_f64]];
    assert!((cell_area(basis) - 1.0).abs() < 1e-12);
}

#[test]
fn test_cell_area_triangular_basis() {
    let basis = [[1.0_f64, 0.0_f64], [0.5_f64, f64::sqrt(3.0) / 2.0]];
    assert!((cell_area(basis) - f64::sqrt(3.0) / 2.0).abs() < 1e-12);
}

#[test]
fn test_cell_area_orientation_independent() {
    let basis = [[1.0_f64, 0.0_f64], [0.5_f64, f64::sqrt(3.0) / 2.0]];
    let swapped_basis = [[0.5_f64, f64::sqrt(3.0) / 2.0], [1.0_f64, 0.0_f64]];
    assert!((cell_area(basis) - cell_area(swapped_basis)).abs() < 1e-12);
}
