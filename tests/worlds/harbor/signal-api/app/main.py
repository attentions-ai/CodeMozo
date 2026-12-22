import os

from fastapi import FastAPI

from app.config import settings  # => import app/config.py::settings
from app.flares import horns, router as flare_router  # => import app/flares.py::horns; import app/flares.py::router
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
# The prefix is a setting that nothing sets, so it is the one the code gives.
app.include_router(flare_router, prefix=settings.flare_prefix)  # => ref ::app; ref app/flares.py::router; ref app/config.py::settings; field app/config.py::Settings.flare_prefix
# A file of settings gives another prefix.
app.include_router(horns, prefix=settings.horn_prefix)  # => ref ::app; ref app/flares.py::horns; ref app/config.py::settings; field app/config.py::Settings.horn_prefix


# Kustomize makes the ConfigMap and the Secret that the Deployment takes.
TIDE = os.getenv("SIGNAL_TIDE")  # => setting harbor-deploy:k8s/kustomization.yaml::signal-tide.SIGNAL_TIDE
KEY = os.getenv("SIGNAL_KEY")  # => setting harbor-deploy:k8s/kustomization.yaml::signal-keys.SIGNAL_KEY
# No workload takes this group.
SPARE = os.getenv("SIGNAL_SPARE")
