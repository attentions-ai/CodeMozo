import httpx
from fastapi.testclient import TestClient

from app.main import app  # => import app/main.py::app

client = TestClient(app)  # => ref app/main.py::app


def test_set_state():
    assert client.put("/cargo-desk/items/7/state/loaded").status_code == 200  # => ref ::client; web app/routes/item_routes.py::set_state


async def test_made_up_address():
    async with httpx.AsyncClient(base_url="http://test") as http:
        await http.put("/cargo-desk/items/7/state/loaded")


async def test_in_process():
    transport = httpx.ASGITransport(app=app)  # => ref app/main.py::app
    async with httpx.AsyncClient(transport=transport, base_url="http://test") as http:
        await http.put("/cargo-desk/items/7/state/loaded")  # => web app/routes/item_routes.py::set_state
