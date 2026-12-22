from flask import Blueprint, jsonify
from flask.views import MethodView

cradles = Blueprint("cradles", __name__)


class CradleView(MethodView):
    def get(self, cradle_id):
        return jsonify({})

    def put(self, cradle_id):
        return jsonify({})

    def weigh(self, cradle_id):
        return 0


def list_cradles():
    return jsonify([])


cradles.add_url_rule("/cradles", view_func=list_cradles, methods=["GET"])  # => ref ::cradles; ref ::list_cradles
