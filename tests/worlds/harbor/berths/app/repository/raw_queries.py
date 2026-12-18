"""Queries that the berths service sends as text. Nothing in the code shows which database they
run on: `harbor.answers.toml` says it is the one of dockyard-db."""

from sqlalchemy import text

FREE = text("SELECT berth_id, name FROM free_berths ORDER BY name")  # ??
BOOK = text("INSERT INTO bookings (berth_id, day) VALUES (:berth, :day)")  # ??
SHOWN = "Select a berth from the list"


def booked_on(day: str) -> str:
    return f"SELECT b.name FROM berths b JOIN bookings k ON k.berth_id = b.berth_id WHERE k.day = '{day}'"  # ??


def renamed(table: str) -> str:
    # The table is a value, so there is nothing to link.
    return "UPDATE " + table + " SET name = %s WHERE berth_id = %s"
