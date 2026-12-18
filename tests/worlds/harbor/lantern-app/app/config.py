from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    signal_url: str  # => setting harbor-deploy:docker-compose.yml::lantern-app.SIGNAL_URL
    glow_level: int = 3  # => setting .env::GLOW_LEVEL; setting harbor-deploy:lantern.env::GLOW_LEVEL
    log_level: str = "info"  # => setting .env::LOG_LEVEL; setting harbor-deploy:docker-compose.yml::lantern-app.LOG_LEVEL
    flicker: bool = False
    beacon_url: str  # => setting harbor-deploy:docker-compose.yml::lantern-app.BEACON_URL
    tide_table_url: str  # => setting .env::TIDE_TABLE_URL
    pilot_url: str


class WickSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="WICK_")

    length: int = 4  # => setting .env::WICK_LENGTH


settings = Settings()  # => call ::Settings
wick = WickSettings()  # => call ::WickSettings
