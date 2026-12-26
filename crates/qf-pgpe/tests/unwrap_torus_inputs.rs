use qf_pgpe::scattering::unwrap_torus;

#[test]
fn unwrap_torus_valid_input() {
    let a = [0.8, 0.9, 0.05, 0.15];
    let l = 1.0;
    let result = unwrap_torus(&a, l);
    let expected = [0.8, 0.9, 1.05, 1.15];

    assert_eq!(result.len(), expected.len());
    for (i, &r) in result.iter().enumerate() {
        assert!((r - expected[i]).abs() < 1e-6);
    }
}

#[test]
#[should_panic(expected = "unwrap_torus requires a finite and strictly positive side length `l`")]
fn unwrap_torus_zero_side() {
    let a = [0.8, 0.9];
    unwrap_torus(&a, 0.0);
}

#[test]
#[should_panic(expected = "unwrap_torus requires a finite and strictly positive side length `l`")]
fn unwrap_torus_negative_side() {
    let a = [0.8, 0.9];
    unwrap_torus(&a, -1.0);
}

#[test]
#[should_panic(expected = "unwrap_torus requires a finite and strictly positive side length `l`")]
fn unwrap_torus_nan_side() {
    let a = [0.8, 0.9];
    unwrap_torus(&a, f64::NAN);
}

#[test]
#[should_panic(expected = "unwrap_torus requires a finite and strictly positive side length `l`")]
fn unwrap_torus_infinite_side() {
    let a = [0.8, 0.9];
    unwrap_torus(&a, f64::INFINITY);
}

#[test]
#[should_panic(expected = "unwrap_torus requires a finite and strictly positive side length `l`")]
fn unwrap_torus_negative_infinite_side() {
    let a = [0.8, 0.9];
    unwrap_torus(&a, f64::NEG_INFINITY);
}
