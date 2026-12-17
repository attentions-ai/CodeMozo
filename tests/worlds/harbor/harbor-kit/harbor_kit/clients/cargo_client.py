from typing import Any, Dict

from harbor_kit.clients.base_client import BaseClient  # => import harbor_kit/clients/base_client.py::BaseClient
from harbor_kit.models.cargo_state import CargoState  # => import harbor_kit/models/cargo_state.py::CargoState


class CargoClient(BaseClient):  # => inherits harbor_kit/clients/base_client.py::BaseClient
    _prefix = "/cargo-desk/items"

    async def move(self, item_id: str, state: CargoState) -> Dict[str, Any]:  # => ref harbor_kit/models/cargo_state.py::CargoState
        return await self._request("PUT", f"/{item_id}/state/{state.value}")  # => call harbor_kit/clients/base_client.py::BaseClient._request; web cargo:app/routes/item_routes.py::set_state
