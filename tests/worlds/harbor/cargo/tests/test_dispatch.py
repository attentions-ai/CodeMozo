from app.service.dispatch_service import DispatchService  # => import app/service/dispatch_service.py::DispatchService


class FakeBerths:
    async def book(self, berth_id, ship):
        return {}

    def only_in_tests(self):
        return None


class FakeKit:
    berths_api = FakeBerths()  # => call ::FakeBerths


async def test_send():
    # A fake given by a test says nothing about what the real code gets.
    await DispatchService(FakeKit()).send("gull")  # => call app/service/dispatch_service.py::DispatchService; call app/service/dispatch_service.py::DispatchService.__init__; call app/service/dispatch_service.py::DispatchService.send; call ::FakeKit
