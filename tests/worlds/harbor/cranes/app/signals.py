class Bell:
    def ring(self, times: int) -> None:
        print("ding " * times)


def bell() -> Bell:  # => ref ::Bell
    return Bell()  # => call ::Bell


def lamp() -> Bell:  # => ref ::Bell
    return Bell()  # => call ::Bell


def gong() -> Bell:  # => ref ::Bell
    return Bell()  # => call ::Bell


def horn() -> None:
    print("toot")


def at_night(signal, quiet=True):
    return signal
