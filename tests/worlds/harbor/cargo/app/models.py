from pydantic import BaseModel


class Item(BaseModel):
    item_id: str
    weight: int = 0

    @property
    def is_heavy(self) -> bool:
        return self.weight > 10  # => field ::Item.weight


class Crate(Item):  # => inherits ::Item
    @property
    def is_heavy(self) -> bool:  # => overrides ::Item.is_heavy
        return True
