from __future__ import annotations

from typing import TYPE_CHECKING

from app.models import Berth  # => import app/models.py::Berth
from harbor_kit.errors import NotFound  # => import harbor-kit:harbor_kit/errors/not_found.py::NotFound
from harbor_kit.logging import get_logger as make_logger  # => import harbor-kit:harbor_kit/logging/setup.py::get_logger

if TYPE_CHECKING:
    from app.repository.base import BerthRepository  # => import app/repository/base.py::BerthRepository

log = make_logger(__name__)  # => call harbor-kit:harbor_kit/logging/setup.py::get_logger


class BerthService:
    def __init__(self, repository: "BerthRepository") -> None:  # => ref app/repository/base.py::BerthRepository
        self.repository = repository

    async def get(self, berth_id: str) -> Berth:  # => ref app/models.py::Berth
        berth = await self.repository.get(berth_id)  # => call app/repository/base.py::BerthRepository.get; field ::BerthService.repository
        if berth is None:
            raise NotFound(berth_id)  # => call harbor-kit:harbor_kit/errors/not_found.py::NotFound; call harbor-kit:harbor_kit/errors/not_found.py::NotFound.__init__
        return berth

    async def book(self, berth_id: str, ship: str) -> Berth:  # => ref app/models.py::Berth
        berth = await self.get(berth_id)  # => call ::BerthService.get
        if berth.is_free():  # => call app/models.py::Berth.is_free
            berth.ship = ship  # => field app/models.py::Berth.ship
        return berth

    async def free(self) -> list[Berth]:  # => ref app/models.py::Berth
        found = await self.repository.free()  # => call app/repository/base.py::BerthRepository.free; field ::BerthService.repository
        for berth in found:
            berth.is_free()  # => call app/models.py::Berth.is_free
        return found


def describe(thing):
    return thing.is_free()  # ??
