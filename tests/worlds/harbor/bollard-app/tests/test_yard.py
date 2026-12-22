from app.yard import tie  # => import app/yard.py::tie


def test_tie():
    assert tie("a") == "aa"  # => call app/yard.py::tie
