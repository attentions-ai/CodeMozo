from typing import List, Optional

from app.config import settings  # => import app/config.py::settings
from app.models import Berth  # => import app/models.py::Berth
from app.repository.base import BerthRepository  # => import app/repository/base.py::BerthRepository


class SqlBerthRepository(BerthRepository):  # => inherits app/repository/base.py::BerthRepository
    def __init__(self) -> None:
        self._url = settings.database_url  # => ref app/config.py::settings; field app/config.py::Settings.database_url

    async def get(self, berth_id: str) -> Optional[Berth]:  # => ref app/models.py::Berth; overrides app/repository/base.py::BerthRepository.get
        return Berth(berth_id)  # => call app/models.py::Berth

    async def free(self) -> List[Berth]:  # => ref app/models.py::Berth; overrides app/repository/base.py::BerthRepository.free
        rows = [Berth(str(n)) for n in range(3)]  # => call app/models.py::Berth
        return [row for row in rows if row.is_free()]  # => call app/models.py::Berth.is_free
