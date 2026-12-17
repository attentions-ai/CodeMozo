"""Same module path as a file in the berths repository, with different contents."""


class BerthService:
    def get(self) -> str:
        return "a local class, not the one from berths"
