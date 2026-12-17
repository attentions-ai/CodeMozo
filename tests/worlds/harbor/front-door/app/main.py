import os

import httpx
import yaml
from fastapi import APIRouter, FastAPI, Request

router = APIRouter()
_PATH = os.getenv("SERVICES_FILE", "app/services.yaml")


@router.api_route("/{service_name}/{endpoint:path}", methods=["GET", "POST", "PUT", "PATCH", "DELETE"])  # => ref ::router
async def forward(service_name: str, endpoint: str, request: Request):
    target = request.app.state.services.get(service_name)
    async with httpx.AsyncClient() as http:
        return await http.request(request.method, f"{target['url']}/{endpoint}")


app = FastAPI()
app.include_router(router)  # => ref ::app; ref ::router
with open(_PATH) as file:  # => ref ::_PATH
    app.state.services = yaml.safe_load(file)["services"]  # => ref ::app
