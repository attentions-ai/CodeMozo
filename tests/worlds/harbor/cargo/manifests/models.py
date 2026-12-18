from django.db import models


# Django names a table after its app and model, manifests_crate, unless Meta names it.
class Crate(models.Model):
    weight = models.IntegerField()
    # Django keeps the key in the column `hold_id`.
    hold = models.ForeignKey("Hold", on_delete=models.CASCADE)

    def heavier(self):
        # Its own table: no use of another, here or in sql/old_manifests.sql
        return models.RawSQL("SELECT count(*) FROM manifests_crate WHERE weight > %s", [self.weight])  # => field ::Crate.weight; column ::Crate.weight


class Hold(models.Model):
    class Meta:
        db_table = "customs_holds"


class Stamped(models.Model):
    """An abstract model has no table of its own."""

    class Meta:
        abstract = True
