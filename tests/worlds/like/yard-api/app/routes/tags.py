from fastapi import APIRouter

from app.models import Tag, TagIn

router = APIRouter(prefix="/tags")


@router.get("/")
def list_tags():
    return []


@router.post("/")
def create_tag(body: TagIn):
    tag = Tag()
    tag.name = body.name
    return tag


@router.delete("/{name}")
def delete_tag(name: str):
    return name
