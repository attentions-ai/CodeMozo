"""Berths and their bookings. The berths service runs on this database."""

import sqlalchemy as sa
from alembic import op

revision = "0001"
down_revision = None


def upgrade():
    op.create_table(
        "berths",
        sa.Column("berth_id", sa.Integer, primary_key=True),
        sa.Column("name", sa.String),
    )
    op.create_table(
        "bookings",
        sa.Column("booking_id", sa.Integer, primary_key=True),
        sa.Column("berth_id", sa.Integer, sa.ForeignKey("berths.berth_id")),  # => relation ::berths; relation ::berths.berth_id
        sa.Column("day", sa.Date),
    )
    op.create_index("ix_bookings_day", "bookings", ["day"])  # => table ::bookings; column ::bookings.day


def downgrade():
    op.drop_table("bookings")  # => table ::bookings
    op.drop_table("berths")  # => table ::berths
