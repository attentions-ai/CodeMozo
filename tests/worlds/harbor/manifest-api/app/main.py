"""The manifests of the ships. The deck's web pages read what these routes answer."""

from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI()


class Stamp(BaseModel):
    by: str
    at: str


class ManifestOut(BaseModel):
    manifest_id: int
    status: str
    stamp: Stamp  # => ref ::Stamp


class ManifestDetail(ManifestOut):  # => inherits ::ManifestOut
    lines: list[str]


class HoldOut(BaseModel):
    hold_id: int


@app.get("/manifests/{manifest_id}", response_model=ManifestDetail)  # => ref ::ManifestDetail; ref ::app; contract openapi.yaml::GET /manifests/{manifestId}
def read_manifest(manifest_id: int):
    return {}


@app.get("/manifests")  # => ref ::app; contract openapi.yaml::GET /manifests
def list_manifests() -> list[ManifestOut]:  # => ref ::ManifestOut
    return []


@app.get("/api/holds/{hold_id}")  # => ref ::app; contract openapi.yaml::GET /api/holds/{holdId}
def read_hold(hold_id: int) -> HoldOut:  # => ref ::HoldOut
    return HoldOut(hold_id=hold_id)  # => call ::HoldOut


class Crew(BaseModel):
    captain: str


def crew_of(manifest_id: int) -> Crew:  # => ref ::Crew
    return Crew(captain="")  # => call ::Crew


# Nothing says what the route answers but what its function gives back.
@app.get("/manifests/{manifest_id}/crew")  # => ref ::app; contract openapi.yaml::GET /manifests/{manifestId}/crew
def read_crew(manifest_id: int):
    return crew_of(manifest_id)  # => call ::crew_of
