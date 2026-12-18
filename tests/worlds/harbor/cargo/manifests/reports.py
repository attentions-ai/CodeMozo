from django.db import connection


def heavy_crates():
    with connection.cursor() as cursor:
        cursor.execute("SELECT id FROM manifests_crate WHERE weight > 100")  # => table manifests/models.py::Crate
        cursor.execute("DELETE FROM customs_holds")  # => table manifests/models.py::Hold
        cursor.execute("SELECT count(*) FROM manifests_stamped")
        # Only the tests make this table.
        cursor.execute("SELECT count(*) FROM tally_fixture")
