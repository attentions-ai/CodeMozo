from app import create_app  # => import app/__init__.py::create_app


# A test that runs the app itself is linked to the route.
def test_read_slip():
    client = create_app().test_client()  # => call app/__init__.py::create_app
    assert client.get("/slips/1").status_code == 200  # => web app/slips.py::read_slip


# Only the route that takes any path fits this call.
def test_unread_path():
    client = create_app().test_client()  # => call app/__init__.py::create_app
    assert client.get("/tide-tables/today").status_code == 200  # ??
