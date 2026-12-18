class HarborError(Exception):
    def __init__(self, message: str) -> None:
        self.message = message

    def to_dict(self) -> dict:
        return {"message": self.message}  # => field ::HarborError.message
