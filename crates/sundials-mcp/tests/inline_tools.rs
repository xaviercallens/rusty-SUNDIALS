//! Tests for the `is_inline_tool` function in the sundials-mcp crate.
//!
//! These tests verify which tools are intended to run inline (in-process) versus
//! those that should run in a worker subprocess for solver isolation.

use sundials_mcp::is_inline_tool;

#[test]
fn test_about_is_inline() {
    assert!(is_inline_tool("about"));
}

#[test]
fn test_list_problems_is_inline() {
    assert!(is_inline_tool("list_problems"));
}

#[test]
fn test_solve_is_not_inline() {
    assert!(!is_inline_tool("solve"));
}

#[test]
fn test_pgpe_run_is_not_inline() {
    assert!(!is_inline_tool("pgpe_run"));
}

#[test]
fn test_cmb_bound_is_not_inline() {
    assert!(!is_inline_tool("cmb_bound"));
}

#[test]
fn test_bao_distances_is_not_inline() {
    assert!(!is_inline_tool("bao_distances"));
}

#[test]
fn test_empty_string_is_not_inline() {
    assert!(!is_inline_tool(""));
}

#[test]
fn test_different_case_is_not_inline() {
    assert!(!is_inline_tool("About"));
}
