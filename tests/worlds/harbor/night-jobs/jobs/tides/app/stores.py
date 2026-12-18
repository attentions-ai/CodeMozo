"""The tides, kept in one table of the same name in each of two databases."""

from sqlalchemy import Column, Float, Integer
from sqlalchemy.orm import declarative_base

Base = declarative_base()


class LiveTide(Base):  # => ref ::Base
    __tablename__ = "tides"

    tide_id = Column(Integer, primary_key=True)
    height = Column(Float)


class OldTide(Base):  # => ref ::Base
    __tablename__ = "tides"

    tide_id = Column(Integer, primary_key=True)
    height = Column(Float)
