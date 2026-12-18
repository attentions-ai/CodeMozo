"""Removes old bookings each night. Nothing shows which database this runs on: bookings is a table
of dockyard-db and of cranes."""

from app.steps import run_step  # => import jobs/clean/app/steps.py::run_step

OLD_BOOKINGS = "DELETE FROM bookings WHERE day < %(cutoff)s"  # ??


def purge() -> int:
    return run_step("purge")  # => call jobs/clean/app/steps.py::run_step
