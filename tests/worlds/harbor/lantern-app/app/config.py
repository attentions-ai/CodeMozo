from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    signal_url: str  # => setting harbor-deploy:docker-compose.yml::lantern-app.SIGNAL_URL
    glow_level: int = 3  # => setting .env::GLOW_LEVEL; setting harbor-deploy:lantern.env::GLOW_LEVEL
    log_level: str = "info"  # => setting .env::LOG_LEVEL; setting harbor-deploy:docker-compose.yml::lantern-app.LOG_LEVEL
    flicker: bool = False


class WickSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="WICK_")

    length: int = 4  # => setting .env::WICK_LENGTH


settings = Settings()  # => call ::Settings
wick = WickSettings()  # => call ::WickSettings
