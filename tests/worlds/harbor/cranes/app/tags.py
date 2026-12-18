class Tags:
    def __init__(self) -> None:
        self.held = {}

    def __getitem__(self, name: str) -> int:
        return self.held.get(name, 0)  # => field ::Tags.held

    def __setitem__(self, name: str, weight: int) -> None:
        self.held[name] = weight  # => field ::Tags.held

    def __delitem__(self, name: str) -> None:
        self.held.pop(name, None)  # => field ::Tags.held


def sort_tags(tags: Tags) -> int:  # => ref ::Tags
    tags["red"] = 2  # => call ::Tags.__setitem__
    tags["blue"] += 1  # => call ::Tags.__getitem__; call ::Tags.__setitem__
    del tags["red"]  # => call ::Tags.__delitem__
    return tags["blue"]  # => call ::Tags.__getitem__
