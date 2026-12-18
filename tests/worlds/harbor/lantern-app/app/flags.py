import os


def flag(name, default=None):
    return os.environ.get(name, default)


def required(name):
    return os.environ[name]


class Lamp:
    def wick(self, key):
        return os.getenv(key)


GLOW = flag("GLOW_LEVEL")  # => call ::flag; setting .env::GLOW_LEVEL; setting harbor-deploy:lantern.env::GLOW_LEVEL
SIZE = required(name="LENGTH")  # => call ::required; setting .env::LENGTH
WICK = Lamp().wick("WICK_LENGTH")  # => call ::Lamp; call ::Lamp.wick; setting .env::WICK_LENGTH


def has(name):
    return name in os.environ


NIGHT = "NIGHT_MODE" in os.environ
LONG = has("WICK_LENGTH")  # => call ::has; setting .env::WICK_LENGTH
SHORT = "LENGTH" not in os.environ  # => setting .env::LENGTH
