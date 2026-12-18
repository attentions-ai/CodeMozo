from django.db import models


# Django names a table after its app and model, manifests_crate, unless Meta names it.
class Crate(models.Model):
    weight = models.IntegerField()

    def heavier(self):
        # Its own table: no use of another, here or in sql/old_manifests.sql
        return models.RawSQL("SELECT count(*) FROM manifests_crate WHERE weight > %s", [self.weight])  # => field ::Crate.weight


class Hold(models.Model):
    class Meta:
        db_table = "customs_holds"


class Stamped(models.Model):
    """An abstract model has no table of its own."""

    class Meta:
        abstract = True
