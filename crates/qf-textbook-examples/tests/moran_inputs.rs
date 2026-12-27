//! Input checks of `qf_textbook_examples::moran_exact`.
use qf_textbook_examples::moran_exact;

#[test]
fn valid_inputs_keep_their_values() {
    assert_eq!(moran_exact(10, 1.0, 3), 0.3);
    assert!((moran_exact(3, 2.0, 1) - 4.0 / 7.0).abs() < 1e-15);
    assert_eq!(moran_exact(5, 2.0, 0), 0.0);
    assert_eq!(moran_exact(5, 2.0, 5), 1.0);
}

#[test]
#[should_panic(expected = "population size")]
fn an_empty_population_panics() {
    moran_exact(0, 1.0, 0);
}

#[test]
#[should_panic(expected = "exceed")]
fn more_mutants_than_individuals_panics() {
    moran_exact(3, 2.0, 4);
}
