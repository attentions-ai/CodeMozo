from pydantic_settings import BaseSettings


class Settings(BaseSettings):
    berths_url: str
    cranes_url: str
    front_door_url: str
    weather_url: str = "https://weather.example/api"
    papers_url: str
    elevator_vendor_url: str
    customs_api_url: str
    tides_url: str
    crate_scales_url: str


settings = Settings()  # => call ::Settings
