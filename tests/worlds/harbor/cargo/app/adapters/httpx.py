"""The same with a package from outside, which is not in these repositories."""

import httpx


def is_error(error: Exception) -> bool:
    return isinstance(error, httpx.HTTPError)
