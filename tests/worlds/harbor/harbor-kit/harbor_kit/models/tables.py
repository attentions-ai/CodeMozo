"""Tables that name each other. A change in one does not run the code of the other."""

from typing import List, Optional

from sqlmodel import Field, Relationship, SQLModel


class Captain(SQLModel, table=True):
    captain_id: int = Field(primary_key=True)
    name: str
    ships: List["Ship"] = Relationship(back_populates="captain")  # => relation ::Ship


class Ship(SQLModel, table=True):
    ship_id: int = Field(primary_key=True)
    captain_id: int = Field(foreign_key="captain.captain_id")  # => relation ::Captain; relation ::Captain.captain_id
    captain: Optional[Captain] = Relationship(back_populates="ships")  # => relation ::Captain


class Voyage(SQLModel):
    # Not a relation: a voyage holds the whole ship.
    ship: Ship  # => ref ::Ship
