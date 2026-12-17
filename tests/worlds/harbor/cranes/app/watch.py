"""A name can get a new meaning further down in the same file."""

import os

from app.signals import at_night, bell, horn, lamp  # => import app/signals.py::at_night; import app/signals.py::bell; import app/signals.py::horn; import app/signals.py::lamp
from app.signals import gong  # => import app/signals.py::gong

spare = bell  # => ref app/signals.py::bell

# From here on `bell` is what the function gave back, and no longer the function.
bell = bell()  # => call app/signals.py::bell

# The new `horn` still runs the old one.
horn = at_night(  # => call app/signals.py::at_night
    horn,  # => ref app/signals.py::horn
    quiet=False,
)

# This may not happen, so `lamp` can be either.
if os.name == "posix":
    lamp = lamp()  # => call app/signals.py::lamp

with gong() as gong:  # => call app/signals.py::gong
    print(gong)

bell.ring(1)  # => ref ::bell; call app/signals.py::Bell.ring


def start_shift():
    bell.ring(8)  # => ref ::bell; call app/signals.py::Bell.ring
    horn()  # => ref ::horn; call app/signals.py::horn
    return [bell, lamp, gong]  # => ref ::bell; ref ::lamp; ref app/signals.py::lamp
