import os

from fastapi import FastAPI

from app.lamps import router as lamp_router  # => import app/lamps.py::router

COLOR = os.environ["BEACON_COLOR"]  # => setting .env::BEACON_COLOR
PORT = int(os.getenv("PORT", "8000"))  # => setting harbor-deploy:docker-compose.yml::signal-api.PORT

MODE = os.getenv("SIGNAL_MODE", "day")  # => setting Dockerfile::SIGNAL_MODE
LAMPS = int(os.environ["SIGNAL_LAMPS"])  # => setting Dockerfile::SIGNAL_LAMPS
WHEELS = os.getenv("WHEEL_ONLY")
DEPTH = os.getenv("SIGNAL_DEPTH")  # => setting harbor-deploy:k8s/signal-api.yaml::signal-api.SIGNAL_DEPTH
SHADE = os.getenv("SIGNAL_SHADE")  # => setting harbor-deploy:k8s/signal-api.yaml::signal-config.SIGNAL_SHADE
GLOW = os.getenv("SIGNAL_GLOW")
HUE = os.getenv("SIGNAL_HUE")

app = FastAPI()


@app.get("/signals/{signal_id}")  # => ref ::app; contract openapi.yaml::GET /signals/{signalId}
def read_signal(signal_id: int):
    return {"id": signal_id}


app.include_router(lamp_router)  # => ref ::app; ref app/lamps.py::router
