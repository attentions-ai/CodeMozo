"""The slipways of the harbor, served by Flask."""

from flask import Flask

from app import crews  # => import app/crews.py
from app.cradles import CradleView, cradles  # => import app/cradles.py::CradleView; import app/cradles.py::cradles
from app.slips import bp as slips_bp  # => import app/slips.py::bp


def health():
    return "ok"


def create_app():
    app = Flask(__name__)
    app.register_blueprint(slips_bp)  # => ref app/slips.py::bp
    # The prefix given here comes in the place of the blueprint's own.
    app.register_blueprint(crews.bp, url_prefix="/crews")  # => ref app/crews.py::bp
    app.register_blueprint(cradles)  # => ref app/cradles.py::cradles
    app.add_url_rule("/health", view_func=health)  # => ref ::health
    app.add_url_rule("/cradles/<int:cradle_id>", view_func=CradleView.as_view("cradle"))  # => ref app/cradles.py::CradleView
    return app
