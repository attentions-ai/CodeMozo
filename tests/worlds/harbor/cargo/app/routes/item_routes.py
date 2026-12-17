from fastapi import APIRouter, Depends

from app.deps import get_service  # => import app/deps.py::get_service
from app.service.item_service import ItemService  # => import app/service/item_service.py::ItemService
from harbor_kit.models.cargo_state import CargoState  # => import harbor-kit:harbor_kit/models/cargo_state.py::CargoState

router = APIRouter(prefix="/items")


@router.api_route("/{item_id}/state/{state}", methods=["PUT", "PATCH"])  # => ref ::router
def set_state(item_id: str, state: CargoState, service: ItemService = Depends(get_service)):  # => ref harbor-kit:harbor_kit/models/cargo_state.py::CargoState; ref app/service/item_service.py::ItemService; ref app/deps.py::get_service
    service.set_state(item_id, state)  # => call app/service/item_service.py::ItemService.set_state
