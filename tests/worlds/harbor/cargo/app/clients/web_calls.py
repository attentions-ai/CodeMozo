"""Web calls made without the shared clients."""

import httpx
import requests

from app.config import settings  # => import app/config.py::settings


async def post_to(url: str, body: dict) -> dict:
    """The address comes from the callers, so each caller is the one that makes the link."""
    async with httpx.AsyncClient() as http:
        return (await http.post(f"{url}", json=body)).json()


async def start_lift(weight: int) -> dict:
    return await post_to(url=f"{settings.cranes_url}/lifts/start", body={"weight": weight})  # => call ::post_to; ref app/config.py::settings; web cranes:app/main.py::start_lift; field app/config.py::Settings.cranes_url


def free_berths() -> list:
    return requests.get(settings.berths_url + "/berths/berth/free?limit=3").json()  # => ref app/config.py::settings; web berths:app/routes/berth_routes.py::list_free_berths; field app/config.py::Settings.berths_url


def same_path_at_another_company() -> dict:
    # Only the path is the same as one of our services. The address says it is somebody else.
    return httpx.post(f"{settings.elevator_vendor_url}/lifts/start").json()  # => ref app/config.py::settings  ??; field app/config.py::Settings.elevator_vendor_url


def weigh_crate() -> dict:
    # The address and the path share a word, but both come from this line. That shows nothing.
    return httpx.post(f"{settings.crate_scales_url}/crate_weight/measure").json()  # => ref app/config.py::settings  ??; field app/config.py::Settings.crate_scales_url


def stamp_papers(paper_id: str) -> dict:
    # A service has a route that ends like this, but nothing proves it is the one.
    return httpx.put(f"{settings.papers_url}/papers/{paper_id}/stamp").json()  # => ref app/config.py::settings  ??; field app/config.py::Settings.papers_url


def customs(body: dict) -> dict:
    # The whole address is a setting.
    return httpx.post(settings.customs_api_url, json=body).json()  # => ref app/config.py::settings  ??; field app/config.py::Settings.customs_api_url


def weigh_here() -> dict:
    # The address is only a host, which says nothing of whose it is. CodeMozo asks about the host.
    return httpx.post("http://localhost:8040/crate_weight/measure").json()  # ??


def tides() -> dict:
    return httpx.get(f"{settings.tides_url}/tides/today").json()  # => ref app/config.py::settings  ??; field app/config.py::Settings.tides_url


class CargoDeskClient:
    """A client with its own address, made up in its constructor."""

    def __init__(self, token: str) -> None:
        self._http = httpx.AsyncClient(
            base_url=f"{settings.front_door_url.rstrip('/')}/cargo-desk/items",  # => ref app/config.py::settings; field app/config.py::Settings.front_door_url
            headers={"token": token},
        )

    async def load(self, item_id: str) -> dict:
        return await self._send("PATCH", f"/{item_id}/state/loaded")  # => call ::CargoDeskClient._send; web app/routes/item_routes.py::set_state

    async def _send(self, method: str, path: str) -> dict:
        response = await self._http.request(method, path)  # => field ::CargoDeskClient._http
        return response.json()
