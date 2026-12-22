# The yard uses these in different ways: it calls one, passes one on, and only names one.
def splice(rope, turns):
    return rope * turns


def coil(rope) -> list:
    return [rope]


class Bollard:
    def __init__(self, post):
        self.post = post

    def hold(self, rope):
        return [self.post, rope]  # => field ::Bollard.post


class IronBollard(Bollard):  # => inherits ::Bollard
    def hold(self, rope):  # => overrides ::Bollard.hold
        return [self.post, rope, "iron"]  # => field ::Bollard.post
