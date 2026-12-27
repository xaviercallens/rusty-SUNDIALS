use qf_yukawa_crystal::phonon::in_fundamental_domain;

#[test]
fn test_inside_domain() {
    // tau = i (x=0, y=1) is inside the fundamental domain.
    assert!(in_fundamental_domain(0.0, 1.0));
    // tau = 2i (x=0, y=2) is also inside.
    assert!(in_fundamental_domain(0.0, 2.0));
}

#[test]
fn test_boundary_corner() {
    // The corner at x = 1/2, y = sqrt(3)/2 lies on the boundary |tau| = 1.
    // It must be accepted due to the tolerance.
    let x = 0.5;
    let y = (3.0_f64).sqrt() / 2.0;
    assert!(in_fundamental_domain(x, y));
}

#[test]
fn test_rejected_inside_unit_circle() {
    // Point inside the unit circle must be rejected.
    assert!(!in_fundamental_domain(0.0, 0.5));
}

#[test]
fn test_rejected_x_range() {
    // Point with |x| > 1/2 must be rejected.
    assert!(!in_fundamental_domain(0.6, 2.0));
}

#[test]
fn test_rejected_lower_half_plane() {
    // Points in the lower half-plane must be rejected even if other conditions hold.
    assert!(!in_fundamental_domain(0.0, -2.0));
}
