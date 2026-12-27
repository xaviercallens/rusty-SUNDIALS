import pytest
from verify_c_vs_rust import parse_robertson_output


def test_parse_robertson_output_multiple_lines_at_final_time():
    output = (
        "t=4.0000e10 1.0e-1 2.0e-6 0.9\nt=4.0000e10 2.0e-1 3.0e-6 0.8\nother line\n"
    )
    result = parse_robertson_output(output)
    assert result == pytest.approx([0.2, 3e-06, 0.8])


def test_parse_robertson_output_short_form_time():
    output = "t=4e10 2.0e-1 3.0e-6 0.8\nother line\n"
    result = parse_robertson_output(output)
    assert result == pytest.approx([0.2, 3e-06, 0.8])
