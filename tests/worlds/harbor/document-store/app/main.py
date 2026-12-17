from fastapi import FastAPI

app = FastAPI()


@app.put("/document-desk/papers/{paper_id}/stamp")  # => ref ::app
def stamp(paper_id: str):
    return {"paper": paper_id}


@app.post("/document-desk/customs/check")  # => ref ::app
def check_customs(body: dict):
    return body
