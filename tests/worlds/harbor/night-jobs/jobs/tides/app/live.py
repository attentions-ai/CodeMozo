"""Reads the live tides. Both models are the table `tides`, and this file uses the live one."""

from app.stores import LiveTide  # => import jobs/tides/app/stores.py::LiveTide

HIGH = "SELECT tide_id FROM tides WHERE height > 3"  # => column jobs/tides/app/stores.py::LiveTide.height; column jobs/tides/app/stores.py::LiveTide.tide_id; table jobs/tides/app/stores.py::LiveTide


def newest(rows: list[LiveTide]) -> LiveTide:  # => ref jobs/tides/app/stores.py::LiveTide
    return rows[-1]
