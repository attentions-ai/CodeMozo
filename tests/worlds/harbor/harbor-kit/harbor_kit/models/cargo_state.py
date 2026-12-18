from enum import Enum


class CargoState(str, Enum):
    WAITING = "waiting"
    LOADED = "loaded"

    @property
    def is_final(self) -> bool:
        return self is CargoState.LOADED  # => ref ::CargoState; field ::CargoState.LOADED
