from typing import Callable, Dict, Optional

import harbor_kit.errors as kit_errors  # => import harbor-kit:harbor_kit/errors/__init__.py
import httpx

import app.models  # => import app/models.py
from app.config import settings  # => import app/config.py::settings
from app.models import Crate, Item  # => import app/models.py::Crate; import app/models.py::Item
from app.service.berth_service import BerthService  # => import app/service/berth_service.py::BerthService
from harbor_kit.clients.berth_client import BerthClient  # => import harbor-kit:harbor_kit/clients/berth_client.py::BerthClient
from harbor_kit.clients.crane_client import CraneClient  # => import harbor-kit:harbor_kit/clients/crane_client.py::CraneClient
from harbor_kit.models.cargo_state import CargoState  # => import harbor-kit:harbor_kit/models/cargo_state.py::CargoState


def _wait(item: Item) -> None:  # => ref app/models.py::Item
    item.item_id = "waiting"


def _load(item: Item) -> None:  # => ref app/models.py::Item
    item.item_id = "loaded"


_ACTIONS: Dict[CargoState, Callable] = {  # => ref harbor-kit:harbor_kit/models/cargo_state.py::CargoState
    CargoState.WAITING: _wait,  # => ref harbor-kit:harbor_kit/models/cargo_state.py::CargoState; ref ::_wait
    CargoState.LOADED: _load,  # => ref harbor-kit:harbor_kit/models/cargo_state.py::CargoState; ref ::_load
}


class ItemService:
    def __init__(self, berths: BerthClient, cranes: Optional[CraneClient] = None) -> None:  # => ref harbor-kit:harbor_kit/clients/berth_client.py::BerthClient; ref harbor-kit:harbor_kit/clients/crane_client.py::CraneClient
        self._berths = berths
        self._cranes = cranes or CraneClient(base_url=settings.cranes_url)  # => call harbor-kit:harbor_kit/clients/crane_client.py::CraneClient; call harbor-kit:harbor_kit/clients/base_client.py::BaseClient.__init__; ref app/config.py::settings
        self._local = BerthService()  # => call app/service/berth_service.py::BerthService
        self._items: Dict[str, Item] = {}  # => ref app/models.py::Item

    async def unload(self, item_id: str) -> Item:  # => ref app/models.py::Item
        item = self._items.get(item_id)
        if item is None:
            raise kit_errors.NotFound(item_id)  # => call harbor-kit:harbor_kit/errors/not_found.py::NotFound; call harbor-kit:harbor_kit/errors/not_found.py::NotFound.__init__
        if item.is_heavy:  # => ref app/models.py::Item.is_heavy
            await self._cranes.lift(item.weight)  # => call harbor-kit:harbor_kit/clients/crane_client.py::CraneClient.lift
        await self._berths.book("7", item_id)  # => call harbor-kit:harbor_kit/clients/berth_client.py::_BerthRoutes.book
        self._local.get()  # => call app/service/berth_service.py::BerthService.get
        return item

    def set_state(self, item_id: str, state: CargoState) -> None:  # => ref harbor-kit:harbor_kit/models/cargo_state.py::CargoState
        _ACTIONS[state](self._items[item_id])  # => ref ::_ACTIONS; call ::_wait; call ::_load

    def new_crate(self) -> app.models.Crate:  # => ref app/models.py::Crate
        return Crate(item_id="1")  # => call app/models.py::Crate


async def berth_through_front_door(berth_id: str) -> dict:
    async with httpx.AsyncClient() as http:
        response = await http.get(f"{settings.front_door_url}/berth-desk/berth/{berth_id}")  # => ref app/config.py::settings; web berths:app/routes/berth_routes.py::read_berth
        return response.json()


async def weather() -> dict:
    async with httpx.AsyncClient(base_url=settings.weather_url) as http:  # => ref app/config.py::settings
        return (await http.get("/berth/free")).json()  # ??
