from typing import Annotated

from fastapi import APIRouter, Depends

from app import deps  # => import app/deps.py
from app.constants import BERTH_ROUTE  # => import app/constants.py::BERTH_ROUTE
from app.service.berth_service import BerthService  # => import app/service/berth_service.py::BerthService

router = APIRouter(prefix=f"/{BERTH_ROUTE}", dependencies=[Depends(deps.get_user)])  # => ref app/constants.py::BERTH_ROUTE; ref app/deps.py::get_user

Service = Annotated[BerthService, Depends(deps.get_service)]  # => ref app/service/berth_service.py::BerthService; ref app/deps.py::get_service


@router.get("/free")  # => ref ::router; contract openapi.yaml::GET /berth/free
async def list_free_berths(service: Service):  # => ref ::Service
    return await service.free()  # => call app/service/berth_service.py::BerthService.free


@router.get("/{berth_id}")  # => ref ::router; contract openapi.yaml::GET /berth/{berthId}
async def read_berth(berth_id: str, service: BerthService = Depends(deps.get_service)):  # => ref app/service/berth_service.py::BerthService; ref app/deps.py::get_service
    return await service.get(berth_id)  # => call app/service/berth_service.py::BerthService.get


@router.post(  # => ref ::router
    "/{berth_id}/bookings",
    status_code=201,
)
async def book_berth(berth_id: str, body: dict, service=Depends(deps.get_service)):  # => ref app/deps.py::get_service
    return await service.book(berth_id, body["ship"])  # => call app/service/berth_service.py::BerthService.book
