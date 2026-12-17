from pydantic_settings import BaseSettings


class Settings(BaseSettings):
    berths_url: str
    cranes_url: str
    front_door_url: str
    weather_url: str = "https://weather.example/api"


settings = Settings()  # => call ::Settings
