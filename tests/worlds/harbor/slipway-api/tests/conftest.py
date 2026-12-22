import pytest
from flask import Flask


@pytest.fixture
def app():
    return Flask("slipway_tests")


@pytest.fixture
def client(app):  # => ref ::app
    return app.test_client()
