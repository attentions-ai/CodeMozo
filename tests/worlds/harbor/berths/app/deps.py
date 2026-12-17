from functools import lru_cache

from fastapi import Depends

from app.repository.base import BerthRepository  # => import app/repository/base.py::BerthRepository
from app.repository.sql_repository import SqlBerthRepository  # => import app/repository/sql_repository.py::SqlBerthRepository
from app.service.berth_service import BerthService  # => import app/service/berth_service.py::BerthService


@lru_cache
def get_repository() -> BerthRepository:  # => ref app/repository/base.py::BerthRepository
    return SqlBerthRepository()  # => call app/repository/sql_repository.py::SqlBerthRepository; call app/repository/sql_repository.py::SqlBerthRepository.__init__


def get_service(repository: BerthRepository = Depends(get_repository)) -> BerthService:  # => ref app/repository/base.py::BerthRepository; ref ::get_repository; ref app/service/berth_service.py::BerthService
    return BerthService(repository)  # => call app/service/berth_service.py::BerthService; call app/service/berth_service.py::BerthService.__init__


def get_user():
    return "guest"
