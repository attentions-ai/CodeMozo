import httpx

from app.config import settings  # => import app/config.py::settings


def fetch_signal(signal_id: int):
    return httpx.get(f"{settings.beacon_url}/signals/{signal_id}").json()  # => ref app/config.py::settings; field app/config.py::Settings.beacon_url; web signal-api:app/main.py::read_signal


def fetch_tides():
    return httpx.get(f"{settings.tide_table_url}/today").json()  # => ref app/config.py::settings; field app/config.py::Settings.tide_table_url
