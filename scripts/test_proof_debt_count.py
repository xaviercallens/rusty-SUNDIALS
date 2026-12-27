from proof_debt import count_source


def test_count_code_token():
    """A word used in code is counted."""
    source = "theorem t : 1 = 1 := by sorry"
    result = count_source(source)
    assert result == {"sorry": 1, "admit": 0, "axiom": 0}


def test_count_ignores_comments():
    """The same word in a -- comment and nested block comments is not counted."""
    source = "-- sorry\n/- outer /- inner -/ sorry -/\ntheorem t : 1 = 1 := by admit"
    result = count_source(source)
    assert result == {"sorry": 0, "admit": 1, "axiom": 0}


def test_count_ignores_string_literals():
    """The same word inside a string literal is not counted."""
    source = 'theorem t : 1 = 1 := by "sorry"'
    result = count_source(source)
    assert result == {"sorry": 0, "admit": 0, "axiom": 0}
