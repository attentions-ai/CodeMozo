from fastapi import FastAPI

from app.routes import tags

app = FastAPI()
app.include_router(tags.router)
