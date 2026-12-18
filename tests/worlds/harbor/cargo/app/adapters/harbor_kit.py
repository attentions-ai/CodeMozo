"""This file has the name of the shared package, but `harbor_kit` below still means the package."""

import harbor_kit  # => import harbor-kit:harbor_kit/__init__.py
from harbor_kit.logging import get_logger  # => import harbor-kit:harbor_kit/logging/setup.py::get_logger


def say(text: str) -> None:
    get_logger("adapters").info(text)  # => call harbor-kit:harbor_kit/logging/setup.py::get_logger
    print(harbor_kit)
