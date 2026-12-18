"""No type hints here: what the objects are is only known from the callers."""

from app.config import settings  # => import app/config.py::settings


class DispatchService:
    def __init__(self, kit_client, log=None):
        self.kit_client = kit_client
        self.log = log

    async def send(self, ship):
        await self.kit_client.berths_api.book("7", ship)  # => call harbor-kit:harbor_kit/clients/berth_client.py::_BerthRoutes.book; field ::DispatchService.kit_client; field harbor-kit:harbor_kit/clients/harbor_client.py::HarborClient.berths_api
        await count_free(self.kit_client.berths_api, limit=3)  # => call ::count_free; field ::DispatchService.kit_client; field harbor-kit:harbor_kit/clients/harbor_client.py::HarborClient.berths_api

    def rows(self):
        lock = None
        try:
            lock = Lock(settings)  # => call ::Lock; call ::Lock.__init__; ref app/config.py::settings

            def stream():
                yield lock.name()  # => call ::Lock.name

            return stream()  # => call ::DispatchService.rows.stream
        except ValueError:
            return None
        finally:
            if lock is not None:
                lock.free()  # => call ::Lock.free


async def count_free(client, limit):
    return (await client.free_berths())[:limit]  # => call harbor-kit:harbor_kit/clients/berth_client.py::_BerthRoutes.free_berths


class Lock:
    def __init__(self, config):
        self.config = config

    def name(self):
        return "lock"

    def free(self):
        self.config = None  # => field ::Lock.config


def unused(thing):
    thing.free()  # ??
    thing.only_in_tests()
