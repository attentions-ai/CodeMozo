from app.watch import bell, start_shift  # => import app/watch.py::bell; import app/watch.py::start_shift


def test_the_bell_rings():
    bell.ring(2)  # => ref app/watch.py::bell; call app/signals.py::Bell.ring
    assert start_shift()  # => call app/watch.py::start_shift
