from flask import Blueprint, jsonify

# The app gives this blueprint another prefix, and Flask then drops this one.
bp = Blueprint("crews", __name__, url_prefix="/hands")


@bp.route("/<crew_id>")  # => ref ::bp
def read_crew(crew_id):
    return jsonify({})
