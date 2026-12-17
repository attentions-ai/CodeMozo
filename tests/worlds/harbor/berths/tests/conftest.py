import pytest

from app.service.berth_service import BerthService  # => import app/service/berth_service.py::BerthService


class FakeRepository:
    async def get(self, berth_id):
        return None


@pytest.fixture
def service() -> BerthService:  # => ref app/service/berth_service.py::BerthService
    return BerthService(FakeRepository())  # => call app/service/berth_service.py::BerthService; call app/service/berth_service.py::BerthService.__init__; call ::FakeRepository
