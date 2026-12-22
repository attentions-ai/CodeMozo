from fastapi.testclient import TestClient

from app.main import app  # => import app/main.py::app

client = TestClient(app)  # => ref app/main.py::app


def test_read_post():
    assert client.get("/posts/1").status_code == 200  # => ref ::client; web app/main.py::read_post
