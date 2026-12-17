from .base import HarborError  # => import harbor_kit/errors/base.py::HarborError


class NotFound(HarborError):  # => inherits harbor_kit/errors/base.py::HarborError
    def __init__(self, what: str) -> None:  # => overrides harbor_kit/errors/base.py::HarborError.__init__
        super().__init__(f"{what} was not found")  # => call harbor_kit/errors/base.py::HarborError.__init__
