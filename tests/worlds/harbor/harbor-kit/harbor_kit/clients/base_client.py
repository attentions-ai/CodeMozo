from typing import Any, Dict, Optional

import httpx

from harbor_kit.errors import HarborError, NotFound  # => import harbor_kit/errors/base.py::HarborError; import harbor_kit/errors/not_found.py::NotFound
from harbor_kit.logging import get_logger  # => import harbor_kit/logging/setup.py::get_logger

logger = get_logger(__name__)  # => call harbor_kit/logging/setup.py::get_logger

_ERRORS = {404: NotFound}  # => ref harbor_kit/errors/not_found.py::NotFound


class BaseClient:
    """Subclasses set ``_prefix``, which is put before every path."""

    _prefix: str = ""

    def __init__(self, base_url: str) -> None:
        self._http = httpx.AsyncClient(base_url=self._clean(base_url))  # => call ::BaseClient._clean

    @staticmethod
    def _clean(base_url: str) -> str:
        return base_url.rstrip("/")

    async def close(self) -> None:
        await self._http.aclose()  # => field ::BaseClient._http

    async def _request(self, method: str, path: str, json_body: Optional[Any] = None) -> Dict[str, Any]:
        url = f"{self._prefix}{path}"  # => field ::BaseClient._prefix
        response = await self._http.request(method=method, url=url, json=json_body)  # => field ::BaseClient._http
        if response.status_code in _ERRORS:  # => ref ::_ERRORS
            raise _ERRORS[response.status_code](url)  # => ref ::_ERRORS; call harbor_kit/errors/not_found.py::NotFound; call harbor_kit/errors/not_found.py::NotFound.__init__
        if response.status_code >= 400:
            logger.error("call failed")  # => ref ::logger
            raise HarborError(url)  # => call harbor_kit/errors/base.py::HarborError; call harbor_kit/errors/base.py::HarborError.__init__
        return response.json()
