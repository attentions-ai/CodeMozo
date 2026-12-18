"""The crew, as SQLAlchemy keeps them. The night jobs read the same tables with SQL."""

from sqlalchemy import Column, DateTime, ForeignKey, Integer, String
from sqlalchemy.orm import Mapped, declarative_base, mapped_column, relationship

Base = declarative_base()


class Stamped:
    """Each table of the crew keeps when its row was made."""

    made_at = Column(DateTime)


class Vessel(Stamped, Base):  # => inherits ::Stamped; ref ::Base
    __tablename__ = "vessels"

    vessel_id = Column(Integer, primary_key=True)
    name = Column(String)


class Sailor(Stamped, Base):  # => inherits ::Stamped; ref ::Base
    __tablename__ = "sailors"

    sailor_id = Column(Integer, primary_key=True)
    # The column is `berth`: the field has another name.
    berth_code = Column("berth", String)
    rank: Mapped[str] = mapped_column(String)
    vessel_id = Column(Integer, ForeignKey("vessels.vessel_id"))  # => relation ::Vessel; relation ::Vessel.vessel_id
    vessel = relationship(Vessel)  # => ref ::Vessel
    LIMIT = 40
