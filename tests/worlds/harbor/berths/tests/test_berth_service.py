from unittest.mock import patch

import pytest

from harbor_kit.errors import NotFound  # => import harbor-kit:harbor_kit/errors/not_found.py::NotFound


async def test_missing_berth(service):  # => ref tests/conftest.py::service
    with pytest.raises(NotFound):  # => ref harbor-kit:harbor_kit/errors/not_found.py::NotFound
        await service.get("7")  # => call app/service/berth_service.py::BerthService.get


def test_patched():
    with patch("app.service.berth_service.describe") as fake:  # => ref app/service/berth_service.py::describe
        fake.return_value = "x"
