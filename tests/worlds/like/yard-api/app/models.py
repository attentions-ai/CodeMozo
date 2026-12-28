from app.base import Dated


class Tag(Dated):
    name: str = ""


class TagIn:
    name: str = ""


class Ship(Dated):
    name: str = ""
    tags: list[Tag] = []
