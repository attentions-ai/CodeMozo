from fastapi import APIRouter

from app.routes import berth_routes  # => import app/routes/berth_routes.py

router = APIRouter()
router.include_router(berth_routes.router)  # => ref ::router; ref app/routes/berth_routes.py::router
