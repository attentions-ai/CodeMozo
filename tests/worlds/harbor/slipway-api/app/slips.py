from flask import Blueprint, jsonify

from app.models import SlipOut  # => import app/models.py::SlipOut

bp = Blueprint("slips", __name__, url_prefix="/slips")


@bp.route("")  # => ref ::bp
def list_slips():
    return jsonify([])


@bp.route("/<int:slip_id>", methods=["GET"])  # => ref ::bp
def read_slip(slip_id):
    return jsonify(SlipOut(slip_id=slip_id, name="north", depth=4.5))  # => call app/models.py::SlipOut


@bp.route("/<int:slip_id>", methods=["PUT", "PATCH"])  # => ref ::bp
def change_slip(slip_id):
    return jsonify({})


# Flask puts one slash between the prefix and a path that starts without one. The number of a slip
# is `int`, so this path is not a slip.
@bp.route("tides.xml")  # => ref ::bp
def tide_feed():
    return ""


@bp.post("")  # => ref ::bp
def add_slip():
    return jsonify({}), 201


@bp.delete("/<int:slip_id>")  # => ref ::bp
def remove_slip(slip_id):
    return "", 204


# Everything below this path is one route.
@bp.route("/plans/<path:plan>")  # => ref ::bp
def read_plan(plan):
    return jsonify({})


# A hook takes any path below its name. That does not make the app a front door for other services.
@bp.route("/hooks/<hook>/<path:rest>", methods=["POST"])  # => ref ::bp
def take_hook(hook, rest):
    return "", 204


# The part of the path has a fixed start: only `chart.` and a format fit it.
@bp.route("/chart.<ext>")  # => ref ::bp
def read_chart(ext):
    return ""


# The route is served under another host name, which the code of a caller does not show.
@bp.route("/pilots", subdomain="pilots")  # => ref ::bp
def list_pilots():
    return jsonify([])


# No app adds this blueprint, so its routes are served nowhere.
spare = Blueprint("spare", __name__, url_prefix="/spares")


@spare.route("/<int:spare_id>")  # => ref ::spare
def read_spare(spare_id):
    return jsonify({})
