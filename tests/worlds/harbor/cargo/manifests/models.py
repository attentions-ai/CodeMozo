from django.db import models


# Django names a table after its app and model, manifests_crate, unless Meta names it.
class Crate(models.Model):
    weight = models.IntegerField()


class Hold(models.Model):
    class Meta:
        db_table = "customs_holds"


class Stamped(models.Model):
    """An abstract model has no table of its own."""

    class Meta:
        abstract = True
