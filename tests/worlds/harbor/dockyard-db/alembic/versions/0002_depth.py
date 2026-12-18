"""How deep each berth is"""

import sqlalchemy as sa
from alembic import op

revision = "0002"
down_revision = "0001"


def upgrade():
    op.add_column("berths", sa.Column("depth", sa.Float))  # => table alembic/versions/0001_berths.py::berths
    op.execute("UPDATE berths SET depth = 12.5")  # => table alembic/versions/0001_berths.py::berths; column ::berths.depth


def downgrade():
    op.drop_column("berths", "depth")  # => table alembic/versions/0001_berths.py::berths; column ::berths.depth
