import httpx

from app.adapters import httpx as ours  # => import app/adapters/httpx.py
from . import harbor_kit  # => import app/adapters/harbor_kit.py


def pick(error: Exception) -> bool:
    harbor_kit.say("picked")  # => call app/adapters/harbor_kit.py::say
    return ours.is_error(error) or isinstance(error, httpx.HTTPError)  # => call app/adapters/httpx.py::is_error
