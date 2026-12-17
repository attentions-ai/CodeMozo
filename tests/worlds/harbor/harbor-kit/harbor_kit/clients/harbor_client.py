from typing import Optional

from harbor_kit.clients.berth_client import BerthClient  # => import harbor_kit/clients/berth_client.py::BerthClient
from harbor_kit.clients.cargo_client import CargoClient  # => import harbor_kit/clients/cargo_client.py::CargoClient

_CLIENTS = {
    "berths_api": BerthClient,  # => ref harbor_kit/clients/berth_client.py::BerthClient
    "cargo_api": CargoClient,  # => ref harbor_kit/clients/cargo_client.py::CargoClient
}


class HarborClient:
    """One client that holds a client for each service."""

    berths_api: Optional[BerthClient]  # => ref harbor_kit/clients/berth_client.py::BerthClient
    cargo_api: Optional[CargoClient]  # => ref harbor_kit/clients/cargo_client.py::CargoClient

    def __init__(self, urls) -> None:
        for name, client_class in _CLIENTS.items():  # => ref ::_CLIENTS
            setattr(self, name, client_class(getattr(urls, name)))  # => call harbor_kit/clients/berth_client.py::BerthClient; call harbor_kit/clients/cargo_client.py::CargoClient; call harbor_kit/clients/base_client.py::BaseClient.__init__
