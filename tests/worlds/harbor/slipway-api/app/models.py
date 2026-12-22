from dataclasses import dataclass


@dataclass
class SlipOut:
    slip_id: int
    name: str
    depth: float
