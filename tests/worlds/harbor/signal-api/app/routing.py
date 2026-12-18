"""The routers of the signals. FastAPI only sees an APIRouter, whatever the class is called."""

from fastapi import APIRouter


class SignalRouter(APIRouter):
    """Every router of the signals is one of these."""

    def note(self, name: str):
        self.tags.append(name)


class LampRouter(SignalRouter):  # => inherits ::SignalRouter
    """The routers of the lamps, a router two classes down"""


class Lamp:
    """No router, though it is made with a prefix and has a method `get`"""

    def __init__(self, prefix: str):
        self.prefix = prefix

    def get(self, path: str):
        return lambda handler: handler
