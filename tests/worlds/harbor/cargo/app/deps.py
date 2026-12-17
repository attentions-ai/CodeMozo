from app.config import settings  # => import app/config.py::settings
from app.service.item_service import ItemService  # => import app/service/item_service.py::ItemService
from harbor_kit.clients.berth_client import BerthClient  # => import harbor-kit:harbor_kit/clients/berth_client.py::BerthClient

_service: ItemService | None = None  # => ref app/service/item_service.py::ItemService


def get_service() -> ItemService:  # => ref app/service/item_service.py::ItemService
    global _service
    if _service is None:  # => ref ::_service
        client = BerthClient(settings.berths_url)  # => call harbor-kit:harbor_kit/clients/berth_client.py::BerthClient; call harbor-kit:harbor_kit/clients/base_client.py::BaseClient.__init__; ref app/config.py::settings
        _service = ItemService(berths=client)  # => call app/service/item_service.py::ItemService; call app/service/item_service.py::ItemService.__init__; ref ::_service
    return _service  # => ref ::_service
