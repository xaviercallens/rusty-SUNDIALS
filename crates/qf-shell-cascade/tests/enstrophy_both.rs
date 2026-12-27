use num_complex::Complex64;
use qf_shell_cascade::{enstrophy_both, enstrophy_max, enstrophy_sum};

/// Test that `enstrophy_both` returns `(sum, max)` in the documented order.
#[test]
fn test_enstrophy_both_order() {
    let k = vec![1.0, 2.0, 4.0];
    // Non-zero on first two shells only.
    let a: Vec<Complex64> = vec![
        Complex64::new(1.0, 0.0),
        Complex64::new(2.0, 0.0),
        Complex64::new(0.0, 0.0),
    ];

    let (sum_from_both, max_from_both) = enstrophy_both(&a, &k);
    let sum_direct = enstrophy_sum(&a, &k);
    let max_direct = enstrophy_max(&a, &k);

    assert_eq!(sum_from_both, sum_direct);
    assert_eq!(max_from_both, max_direct);
}

/// Test on a small example computed by hand: three shells with k=[1, 2, 4] and amplitudes [1+0i, 2+0i, 3+0i].
/// Shell terms: t0 = 0.5*1^2*1^2 = 0.5; t1 = 0.5*2^2*2^2 = 8.0; t2 = 0.5*4^2*3^2 = 72.0.
/// Expected sum = 0.5 + 8.0 + 72.0 = 80.5; expected max = 72.0.
#[test]
fn test_enstrophy_both_hand_computed() {
    let k = vec![1.0, 2.0, 4.0];
    let a: Vec<Complex64> = vec![
        Complex64::new(1.0, 0.0),
        Complex64::new(2.0, 0.0),
        Complex64::new(3.0, 0.0),
    ];

    let (sum_from_both, max_from_both) = enstrophy_both(&a, &k);

    // Hand-computed expected values with a small tolerance for floating point.
    const EXPECTED_SUM: f64 = 80.5;
    const EXPECTED_MAX: f64 = 72.0;
    const TOL: f64 = 1e-9;

    assert!(
        (sum_from_both - EXPECTED_SUM).abs() < TOL,
        "Expected sum {} but got {}",
        EXPECTED_SUM,
        sum_from_both
    );
    assert!(
        (max_from_both - EXPECTED_MAX).abs() < TOL,
        "Expected max {} but got {}",
        EXPECTED_MAX,
        max_from_both
    );
    // Ensure maximum is not larger than the sum.
    assert!(
        max_from_both <= sum_from_both + TOL,
        "Max {} should not exceed sum {}",
        max_from_both,
        sum_from_both
    );
}

/// Test that both components are equal when a single shell is non-zero.
#[test]
fn test_enstrophy_both_single_shell() {
    let k = vec![5.0];
    let a: Vec<Complex64> = vec![Complex64::new(2.0, 0.0)];

    let (sum_from_both, max_from_both) = enstrophy_both(&a, &k);

    // For a single shell, sum == max.
    assert_eq!(sum_from_both, max_from_both);
}
