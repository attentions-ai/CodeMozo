import os

import httpx

from app.config import settings  # => import app/config.py::settings


def fetch_signal(signal_id: int):
    return httpx.get(f"{settings.beacon_url}/signals/{signal_id}").json()  # => ref app/config.py::settings; field app/config.py::Settings.beacon_url; web signal-api:app/main.py::read_signal


def fetch_tides():
    return httpx.get(f"{settings.tide_table_url}/today").json()  # => ref app/config.py::settings; field app/config.py::Settings.tide_table_url


# The pilots' service has no route that CodeMozo reads, but its contract says what it answers.
def fetch_boardings(pilot_id: int):
    return httpx.get(f"{settings.pilot_url}/v2/pilots/{pilot_id}/boardings").json()  # => ref app/config.py::settings; field app/config.py::Settings.pilot_url; web pilot-api:api/swagger.json::GET /pilots/{pilotId}/boardings


# The path starts with the name of the service. The copy of its contract that the signals' documents
# keep is no route of it.
def fetch_signal_by_path(signal_id: int):
    return httpx.get(f"{os.environ['HARBOR_URL']}/signals/{signal_id}").json()  # => web signal-api:app/main.py::read_signal


# A route of a router made from a class of the code that is FastAPI's router
def fetch_lamp(lamp_id: int):
    return httpx.get(f"{settings.beacon_url}/lamps/{lamp_id}").json()  # => ref app/config.py::settings; field app/config.py::Settings.beacon_url; web signal-api:app/lamps.py::read_lamp


# The signals add the flares at the prefix that a setting gives, and nothing sets it.
def fetch_flare(flare_id: int):
    return httpx.get(f"{settings.beacon_url}/flares/{flare_id}").json()  # => ref app/config.py::settings; field app/config.py::Settings.beacon_url; web signal-api:app/flares.py::read_flare


# The horns are not at the prefix that the code gives, because a file of settings sets another one.
def fetch_horn(horn_id: int):
    return httpx.get(f"{settings.beacon_url}/horns/{horn_id}").json()  # ?? ref app/config.py::settings; field app/config.py::Settings.beacon_url
