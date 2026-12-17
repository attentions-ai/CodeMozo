from abc import ABC, abstractmethod
from typing import List, Optional

from app.models import Berth  # => import app/models.py::Berth


class BerthRepository(ABC):
    @abstractmethod
    async def get(self, berth_id: str) -> Optional[Berth]:  # => ref app/models.py::Berth
        ...

    @abstractmethod
    async def free(self) -> List[Berth]: ...  # => ref app/models.py::Berth
