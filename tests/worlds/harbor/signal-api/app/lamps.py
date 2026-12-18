from app.routing import Lamp, LampRouter  # => import app/routing.py::Lamp; import app/routing.py::LampRouter

router = LampRouter(prefix="/lamps")  # => call app/routing.py::LampRouter
router.note("lamps")  # => ref ::router; call app/routing.py::SignalRouter.note
shelf = Lamp(prefix="/shelf")  # => call app/routing.py::Lamp; call app/routing.py::Lamp.__init__


@router.get("/{lamp_id}")  # => ref ::router; contract openapi.yaml::GET /lamps/{lampId}
def read_lamp(lamp_id: int):
    return {"id": lamp_id}


@router.get("/")  # => ref ::router
def list_lamps(room: str | None = None):
    return []


@router.post("/{lamp_id}/dim")  # => ref ::router
def dim_lamp(lamp_id: int):
    return {"id": lamp_id}


@shelf.get("/{lamp_id}")  # => ref ::shelf; call app/routing.py::Lamp.get
def read_shelf(lamp_id: int):
    return {"id": lamp_id}


# FastAPI's contract writes `{name:path}`, which takes the rest of the path, as `{name}`.
@router.get("/{lamp_id}/logs/{name:path}")  # => ref ::router; contract openapi.yaml::GET /lamps/{lampId}/logs/{name}
def read_log(lamp_id: int, name: str):
    return {"name": name}
