//! Tests for the velocity grid of `qf_vlasov1d::Grid`: cell centres `v_j = -vmax + (j + 1/2) dv`.
use qf_vlasov1d::Grid;

fn grid() -> Grid {
    Grid::new(4.0 * std::f64::consts::PI, 32, 8, 6.0)
}

#[test]
fn dv_is_the_cell_width() {
    assert!((grid().dv() - 1.5).abs() < 1e-15);
}

#[test]
fn v_grid_holds_the_cell_centres() {
    let g = grid();
    let v = g.v_grid();
    assert_eq!(v.len(), g.nv);
    for (j, &vj) in v.iter().enumerate() {
        assert_eq!(vj, g.v(j));
    }
    for w in v.windows(2) {
        assert!((w[1] - w[0] - g.dv()).abs() < 1e-12);
    }
}

#[test]
fn the_first_and_last_centres_are_half_a_cell_inside() {
    let g = grid();
    assert!((g.v(0) - (-g.vmax + 0.5 * g.dv())).abs() < 1e-12);
    assert!((g.v(g.nv - 1) - (g.vmax - 0.5 * g.dv())).abs() < 1e-12);
}

#[test]
fn the_grid_is_symmetric_about_zero() {
    let g = grid();
    let v = g.v_grid();
    for j in 0..g.nv {
        assert!((v[j] + v[g.nv - 1 - j]).abs() < 1e-12, "j = {j}");
    }
    assert!((v.iter().sum::<f64>()).abs() < 1e-12);
}
