from fastapi import FastAPI, Request

from app.constants import SERVICE_NAME  # => import app/constants.py::SERVICE_NAME
from app.router import router  # => import app/router.py::router
from harbor_kit.errors import HarborError  # => import harbor-kit:harbor_kit/errors/base.py::HarborError


async def open_harbor(app: FastAPI):
    yield


app = FastAPI(title=SERVICE_NAME, lifespan=open_harbor)  # => ref app/constants.py::SERVICE_NAME; ref ::open_harbor
app.state.is_open = True  # => ref ::app
app.include_router(router, prefix=f"/{SERVICE_NAME}")  # => ref ::app; ref app/router.py::router; ref app/constants.py::SERVICE_NAME


@app.exception_handler(HarborError)  # => ref ::app; ref harbor-kit:harbor_kit/errors/base.py::HarborError
async def on_error(request: Request, error: HarborError):  # => ref harbor-kit:harbor_kit/errors/base.py::HarborError
    return error.to_dict()  # => call harbor-kit:harbor_kit/errors/base.py::HarborError.to_dict


@app.get("/health")  # => ref ::app
def health():
    return "ok"
