"""At night a second door sends the calls on, with the same list of services."""

from fastapi import FastAPI, Request

night = FastAPI()


@night.api_route("/{service_name}/{endpoint:path}", methods=["GET"])  # => ref ::night
async def forward_at_night(service_name: str, endpoint: str, request: Request):
    return None
