from fastapi import APIRouter, FastAPI

from app.routes.item_routes import router as item_router  # => import app/routes/item_routes.py::router

desk = APIRouter(prefix="/cargo-desk")
desk.include_router(item_router)  # => ref ::desk; ref app/routes/item_routes.py::router


def create_app() -> FastAPI:
    app = FastAPI()
    app.include_router(desk)  # => ref ::desk
    return app


app = create_app()  # => call ::create_app
