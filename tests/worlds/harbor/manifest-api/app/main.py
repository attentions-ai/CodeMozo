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


@app.get("/manifests/{manifest_id}", response_model=ManifestDetail)  # => ref ::ManifestDetail; ref ::app
def read_manifest(manifest_id: int):
    return {}


@app.get("/manifests")  # => ref ::app
def list_manifests() -> list[ManifestOut]:  # => ref ::ManifestOut
    return []


@app.get("/api/holds/{hold_id}")  # => ref ::app
def read_hold(hold_id: int) -> HoldOut:  # => ref ::HoldOut
    return HoldOut(hold_id=hold_id)  # => call ::HoldOut
