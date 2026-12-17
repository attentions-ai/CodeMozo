import httpx

from harbor_kit.clients.berth_client import BerthClient  # => import harbor_kit/clients/berth_client.py::BerthClient


async def test_get_berth():
    client = BerthClient(base_url="http://test")  # => call harbor_kit/clients/berth_client.py::BerthClient; call harbor_kit/clients/base_client.py::BaseClient.__init__
    assert await client.get_berth("7")  # => call harbor_kit/clients/berth_client.py::_BerthRoutes.get_berth


async def test_outside_address():
    async with httpx.AsyncClient() as http:
        await http.get("http://made-up.example/berths/berth/7")
