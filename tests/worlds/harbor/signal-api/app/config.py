"""The settings of the signals. A setting that nothing sets keeps the value that the code gives it."""

from pydantic_settings import BaseSettings


class Settings(BaseSettings):
    flare_prefix: str = "/flares"
    horn_prefix: str = "/horns"  # => setting .env::HORN_PREFIX


settings = Settings()  # => call ::Settings
