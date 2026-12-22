"""The tender asks the slipways' service, which Flask serves."""

import os

import requests

# The setting is named after the service, slipway-api.
SLIPWAY = os.environ["SLIPWAY_API_URL"]


def list_slips():
    return requests.get(f"{SLIPWAY}/slips").json()  # => ref ::SLIPWAY; web slipway-api:app/slips.py::list_slips


def read_slip(slip_id):
    return requests.get(f"{SLIPWAY}/slips/{slip_id}").json()  # => ref ::SLIPWAY; web slipway-api:app/slips.py::read_slip


def read_tides():
    return requests.get(f"{SLIPWAY}/slips/tides.xml").text  # => ref ::SLIPWAY; web slipway-api:app/slips.py::tide_feed


def rename_slip(slip_id, name):
    return requests.patch(f"{SLIPWAY}/slips/{slip_id}", json={"name": name})  # => ref ::SLIPWAY; web slipway-api:app/slips.py::change_slip


def add_slip(name):
    return requests.post(f"{SLIPWAY}/slips", json={"name": name})  # => ref ::SLIPWAY; web slipway-api:app/slips.py::add_slip


def remove_slip(slip_id):
    return requests.delete(f"{SLIPWAY}/slips/{slip_id}")  # => ref ::SLIPWAY; web slipway-api:app/slips.py::remove_slip


def read_plan(deck, sheet):
    return requests.get(f"{SLIPWAY}/slips/plans/{deck}/{sheet}.pdf").content  # => ref ::SLIPWAY; web slipway-api:app/slips.py::read_plan


# The app gives the blueprint of the crews the prefix `/crews`.
def read_crew(crew_id):
    return requests.get(f"{SLIPWAY}/crews/{crew_id}").json()  # => ref ::SLIPWAY; web slipway-api:app/crews.py::read_crew


# The blueprint's own prefix was dropped, so nothing is served there.
def read_hand(crew_id):
    return requests.get(f"{SLIPWAY}/hands/{crew_id}").json()  # ?? ref ::SLIPWAY


def health():
    return requests.get(f"{SLIPWAY}/health").text  # => ref ::SLIPWAY; web slipway-api:app/__init__.py::health


def list_cradles():
    return requests.get(f"{SLIPWAY}/cradles").json()  # => ref ::SLIPWAY; web slipway-api:app/cradles.py::list_cradles


# A class of views has one function for each HTTP method.
def read_cradle(cradle_id):
    return requests.get(f"{SLIPWAY}/cradles/{cradle_id}").json()  # => ref ::SLIPWAY; web slipway-api:app/cradles.py::CradleView.get


def move_cradle(cradle_id):
    return requests.put(f"{SLIPWAY}/cradles/{cradle_id}", json={})  # => ref ::SLIPWAY; web slipway-api:app/cradles.py::CradleView.put


# The class has no function for DELETE.
def drop_cradle(cradle_id):
    return requests.delete(f"{SLIPWAY}/cradles/{cradle_id}")  # ?? ref ::SLIPWAY


# No app adds the blueprint of the spares.
def read_spare(spare_id):
    return requests.get(f"{SLIPWAY}/spares/{spare_id}").json()  # ?? ref ::SLIPWAY


def read_chart():
    return requests.get(f"{SLIPWAY}/slips/chart.svg").text  # => ref ::SLIPWAY; web slipway-api:app/slips.py::read_chart


# No route has this path. The route of the chart does not take it.
def read_ledger():
    return requests.get(f"{SLIPWAY}/slips/ledger").text  # ?? ref ::SLIPWAY


# The address is a setting that nothing sets, and the path is one that the slipways serve too.
def yard_health():
    return requests.get(os.environ["YARD_URL"] + "/health").text  # ??


# The route is under another host name than the one of the setting.
def list_pilots():
    return requests.get(f"{SLIPWAY}/slips/pilots").json()  # ?? ref ::SLIPWAY
