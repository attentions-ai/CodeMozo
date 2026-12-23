"""The gangways of the harbor. The pages of gangway-ui keep what these routes answer and read it later."""

from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI()


class Rail(BaseModel):
    maker: str
    height_cm: int


class Tread(BaseModel):
    width: int


class GangwayOut(BaseModel):
    gangway_id: int
    name: str
    # A list has a length too.
    length: int
    rail: Rail  # => ref ::Rail
    treads: list[Tread]  # => ref ::Tread


class Watch(BaseModel):
    keeper: str
    name: str


@app.get("/gangways", response_model=list[GangwayOut])  # => ref ::GangwayOut; ref ::app
def list_gangways():
    return []


@app.get("/gangways/{gangway_id}")  # => ref ::app
def read_gangway(gangway_id: int) -> GangwayOut:  # => ref ::GangwayOut
    return GangwayOut(gangway_id=gangway_id, name="", length=0, rail=Rail(maker="", height_cm=0), treads=[])  # => call ::GangwayOut; call ::Rail


@app.get("/gangways/{gangway_id}/watch")  # => ref ::app
def read_watch(gangway_id: int) -> Watch:  # => ref ::Watch
    return Watch(keeper="", name="")  # => call ::Watch


# The answer is a dict, which has no fields that CodeMozo knows.
@app.get("/gangways/{gangway_id}/log")  # => ref ::app
def read_log(gangway_id: int):
    return {"lines": []}
