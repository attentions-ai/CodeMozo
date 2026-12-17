"""A folder with the same name as an outside package."""

from alembic import op


def upgrade():
    op.execute("SELECT 1")
