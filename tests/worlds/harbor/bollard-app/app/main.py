from fastapi import FastAPI

from app.yard import tie  # => import app/yard.py::tie

app = FastAPI()


@app.get("/posts/{post_id}")  # => ref ::app
def read_post(post_id: int):
    return {"id": post_id, "rope": tie("a")}  # => call app/yard.py::tie


# Code of the app calls the function of the route by its name, not by its address.
def first_post():
    return read_post(1)  # => call ::read_post
