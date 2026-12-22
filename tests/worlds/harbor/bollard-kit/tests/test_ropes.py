from bollard_kit.ropes import splice  # => import bollard_kit/ropes.py::splice


def test_splice():
    assert splice("a", 2) == "aa"  # => call bollard_kit/ropes.py::splice
