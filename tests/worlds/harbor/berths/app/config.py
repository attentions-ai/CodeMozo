from pydantic_settings import BaseSettings


class Settings(BaseSettings):
    database_url: str = "sqlite://"


settings = Settings()  # => call ::Settings
