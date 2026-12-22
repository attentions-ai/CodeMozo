from bollard_kit.ropes import Bollard, coil, splice  # => import bollard-kit:bollard_kit/ropes.py::Bollard; import bollard-kit:bollard_kit/ropes.py::coil; import bollard-kit:bollard_kit/ropes.py::splice


def tie(rope):
    return splice(rope, 2)  # => call bollard-kit:bollard_kit/ropes.py::splice


# The function is passed on, and whoever gets it calls it.
def plan(ropes):
    return list(map(splice, ropes, ropes))  # => ref bollard-kit:bollard_kit/ropes.py::splice


def moor(bollard: Bollard, rope):  # => ref bollard-kit:bollard_kit/ropes.py::Bollard
    return bollard.hold(rope)  # => call bollard-kit:bollard_kit/ropes.py::Bollard.hold
