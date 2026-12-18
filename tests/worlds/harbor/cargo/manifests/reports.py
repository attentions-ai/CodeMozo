from django.db import connection


def heavy_crates():
    with connection.cursor() as cursor:
        cursor.execute("SELECT id FROM manifests_crate WHERE weight > 100 AND hold_id = 1")  # => table manifests/models.py::Crate; column manifests/models.py::Crate.weight; column manifests/models.py::Crate.hold
        cursor.execute("DELETE FROM customs_holds")  # => table manifests/models.py::Hold
        cursor.execute("SELECT count(*) FROM manifests_stamped")
        # Only the tests make this table.
        cursor.execute("SELECT count(*) FROM tally_fixture")
