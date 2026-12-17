from fastapi import FastAPI

from app.winch import Winch  # => import app/winch.py::Winch

app = FastAPI()


@app.post("/lifts/start")  # => ref ::app
async def start_lift(body: dict):
    with Winch(body["weight"]) as winch:  # => call app/winch.py::Winch; call app/winch.py::Winch.__init__; call app/winch.py::Winch.__enter__; call app/winch.py::Winch.__exit__
        return winch.pull()  # => call app/winch.py::Winch.pull
