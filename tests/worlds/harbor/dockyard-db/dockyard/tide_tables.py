"""Tables that SQLAlchemy Core defines, without model classes."""

import sqlalchemy as sa

metadata = sa.MetaData()

tide_marks = sa.Table(
    "tide_marks",
    metadata,  # => ref ::metadata
    sa.Column("berth_id", sa.Integer, sa.ForeignKey("berths.berth_id")),  # => relation alembic/versions/0001_berths.py::berths; relation alembic/versions/0001_berths.py::berths.berth_id
    sa.Column("height", sa.Float),
)


def highest():
    """Select the highest marks from tide_marks, one for each berth. A docstring is not SQL."""
    return "SELECT berth_id, max(height) FROM tide_marks GROUP BY berth_id"  # => table ::tide_marks; column ::tide_marks.berth_id; column ::tide_marks.height
