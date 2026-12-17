from typing import Any, Dict

from harbor_kit.clients.base_client import BaseClient  # => import harbor_kit/clients/base_client.py::BaseClient


class _BerthRoutes:
    async def get_berth(self, berth_id: str) -> Dict[str, Any]:
        return await self._request(method="GET", path=f"/berth/{berth_id}")  # => call harbor_kit/clients/base_client.py::BaseClient._request; web berths:app/routes/berth_routes.py::read_berth

    async def book(self, berth_id: str, ship: str) -> Dict[str, Any]:
        return await self._request(  # => call harbor_kit/clients/base_client.py::BaseClient._request; web berths:app/routes/berth_routes.py::book_berth
            method="POST",
            path=f"/berth/{berth_id}/bookings",
            json_body={"ship": ship},
        )

    async def free_berths(self) -> Dict[str, Any]:
        return await self._request("GET", "/berth/free")  # => call harbor_kit/clients/base_client.py::BaseClient._request; web berths:app/routes/berth_routes.py::list_free_berths

    async def is_free(self, berth_id: str) -> bool:
        return await self._ask(f"/berth/{berth_id}")  # => call ::_BerthRoutes._ask; web berths:app/routes/berth_routes.py::read_berth

    async def _ask(self, path: str) -> bool:
        return bool(await self._request("GET", path))  # => call harbor_kit/clients/base_client.py::BaseClient._request

    async def old_report(self) -> Dict[str, Any]:
        return await self._request("GET", "/berth/report/old")  # => call harbor_kit/clients/base_client.py::BaseClient._request  ??


class BerthClient(_BerthRoutes, BaseClient):  # => inherits ::_BerthRoutes; inherits harbor_kit/clients/base_client.py::BaseClient
    """Client for the berths service."""

    _prefix = "/berths"
