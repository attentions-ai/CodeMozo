# Each test puts its own route on the app of the fixture, and each test gets a new app.
# A call goes to the route of its own test, never to the route of another test.
def test_winch_up(app, client):  # => ref tests/conftest.py::app; ref tests/conftest.py::client
    @app.route("/")
    def up():
        return "up"

    assert client.get("/").data == b"up"  # => web ::test_winch_up.up


def test_winch_down(app, client):  # => ref tests/conftest.py::app; ref tests/conftest.py::client
    @app.route("/")
    def down():
        return "down"

    assert client.get("/").data == b"down"  # => web ::test_winch_down.down


# This test sets no route. The routes of the other tests are not on its app.
def test_winch_idle(client):  # => ref tests/conftest.py::client
    assert client.get("/").status_code == 404  # ??


# A call that names another host may not reach the route, so it gets no link.
def test_winch_other_host(app, client):  # => ref tests/conftest.py::app; ref tests/conftest.py::client
    @app.route("/")
    def here():
        return "here"

    assert client.get("/", base_url="http://yard.harbor.test").status_code == 404
