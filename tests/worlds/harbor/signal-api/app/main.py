import os

from fastapi import FastAPI

COLOR = os.environ["BEACON_COLOR"]  # => setting .env::BEACON_COLOR
PORT = int(os.getenv("PORT", "8000"))  # => setting harbor-deploy:docker-compose.yml::signal-api.PORT

MODE = os.getenv("SIGNAL_MODE", "day")  # => setting Dockerfile::SIGNAL_MODE
LAMPS = int(os.environ["SIGNAL_LAMPS"])  # => setting Dockerfile::SIGNAL_LAMPS
WHEELS = os.getenv("WHEEL_ONLY")

app = FastAPI()


@app.get("/signals/{signal_id}")  # => ref ::app
def read_signal(signal_id: int):
    return {"id": signal_id}
