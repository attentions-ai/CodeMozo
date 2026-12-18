try:
    from fast_winch import pull_fast
except ImportError:
    pull_fast = None


class Winch:
    def __init__(self, weight: int) -> None:
        self.weight = weight

    def __enter__(self):
        return self

    def __exit__(self, *error) -> None:
        self.weight = 0  # => field ::Winch.weight

    def pull(self) -> int:
        if pull_fast:  # => ref ::pull_fast
            return pull_fast(self.weight)  # => ref ::pull_fast; field ::Winch.weight
        return self._count(pull=lambda: self.weight)  # => call ::Winch._count; field ::Winch.weight

    def _count(self, pull) -> int:
        return pull()
