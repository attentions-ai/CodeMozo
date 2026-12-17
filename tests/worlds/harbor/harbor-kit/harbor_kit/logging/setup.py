import logging
from logging import Logger

FORMAT = "%(levelname)s %(message)s"


def get_logger(name: str) -> Logger:
    logging.basicConfig(format=FORMAT)  # => ref ::FORMAT
    return logging.getLogger(name)
