import importlib
from importlib import import_module

from latch import locks  # => import latch/locks.py


def open_door():
    found = importlib.import_module("latch.locks")  # => import latch/locks.py
    return found.turn()  # => call latch/locks.py::turn


def shut_door():
    found = import_module("latch.locks")  # => import latch/locks.py
    return found.Bolt().slide()  # => call latch/locks.py::Bolt; call latch/locks.py::Bolt.slide


def side_door():
    found = import_module(".locks", "latch")  # => import latch/locks.py
    return found.turn()  # => call latch/locks.py::turn


def old_door():
    __import__("latch.locks")  # => import latch/locks.py


# The name of the module is made when the code runs, so nothing is linked.
def any_door(name):
    found = importlib.import_module("latch." + name)  # ??
    return found.turn()


# A module that is not in the code is no link and no unknown.
def far_door():
    return importlib.import_module("json")


def pick(name):
    turn = getattr(locks, "turn")  # => ref latch/locks.py::turn
    turn()  # => call latch/locks.py::turn
    return getattr(locks, name)  # ??


WHICH = "turn"
WHERE = "latch.locks"


# A constant is text that the code gives.
def by_constant():
    found = importlib.import_module(WHERE)  # => import latch/locks.py; ref ::WHERE
    return getattr(found, WHICH)  # => ref latch/locks.py::turn; ref ::WHICH


# A variable of the function is no constant: the code can give it another value on the way.
def by_variable(name):
    which = name.lower()
    if which == "spin":
        which = "turn"
    return getattr(locks, which)  # ??
