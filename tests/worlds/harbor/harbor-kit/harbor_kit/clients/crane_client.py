from typing import Any, Dict

from harbor_kit.clients.base_client import BaseClient  # => import harbor_kit/clients/base_client.py::BaseClient


class CraneClient(BaseClient):  # => inherits harbor_kit/clients/base_client.py::BaseClient
    """The cranes service has no prefix of its own."""

    _prefix = ""

    async def lift(self, weight: int) -> Dict[str, Any]:
        return await self._request("POST", "/lifts/start", {"weight": weight})  # => call harbor_kit/clients/base_client.py::BaseClient._request; web cranes:app/main.py::start_lift
