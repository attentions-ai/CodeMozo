from fastapi import FastAPI

app = FastAPI()


@app.get("/tallies/{tally_id}")  # => ref ::app; contract openapi.yaml::GET /tallies/{tallyId}
def read_tally(tally_id: int):
    return {"id": tally_id}


@app.get("/scales")  # => ref ::app; contract openapi.yaml::GET /scales
def list_scales():
    return []


@app.get("/weights")  # => ref ::app; contract openapi.yaml::GET /weights
def list_weights():
    return []
