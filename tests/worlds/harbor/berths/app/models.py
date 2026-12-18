from dataclasses import dataclass


@dataclass
class Berth:
    berth_id: str
    ship: str = ""

    def is_free(self) -> bool:
        return not self.ship  # => field ::Berth.ship

    @classmethod
    def empty(cls) -> "Berth":  # => ref ::Berth
        return cls("0")  # => call ::Berth
