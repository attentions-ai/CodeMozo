from fastapi import Depends

from app.config import settings  # => import app/config.py::settings
from app.service.dispatch_service import DispatchService  # => import app/service/dispatch_service.py::DispatchService
from app.service.item_service import ItemService  # => import app/service/item_service.py::ItemService
from harbor_kit.clients.berth_client import BerthClient  # => import harbor-kit:harbor_kit/clients/berth_client.py::BerthClient
from harbor_kit.clients.harbor_client import HarborClient  # => import harbor-kit:harbor_kit/clients/harbor_client.py::HarborClient

_service: ItemService | None = None  # => ref app/service/item_service.py::ItemService


def get_service() -> ItemService:  # => ref app/service/item_service.py::ItemService
    global _service
    if _service is None:  # => ref ::_service
        client = BerthClient(settings.berths_url)  # => call harbor-kit:harbor_kit/clients/berth_client.py::BerthClient; call harbor-kit:harbor_kit/clients/base_client.py::BaseClient.__init__; ref app/config.py::settings; field app/config.py::Settings.berths_url
        _service = ItemService(berths=client)  # => call app/service/item_service.py::ItemService; call app/service/item_service.py::ItemService.__init__; ref ::_service
    return _service  # => ref ::_service


def get_kit_client():
    return HarborClient(settings)  # => call harbor-kit:harbor_kit/clients/harbor_client.py::HarborClient; call harbor-kit:harbor_kit/clients/harbor_client.py::HarborClient.__init__; ref app/config.py::settings


def get_dispatch(kit_client=Depends(get_kit_client)):  # => ref ::get_kit_client
    return DispatchService(kit_client)  # => call app/service/dispatch_service.py::DispatchService; call app/service/dispatch_service.py::DispatchService.__init__
