from fastapi import APIRouter

router = APIRouter()
horns = APIRouter()


@router.get("/{flare_id}")  # => ref ::router
def read_flare(flare_id: int):
    return {"id": flare_id}


@horns.get("/{horn_id}")  # => ref ::horns
def read_horn(horn_id: int):
    return {"id": horn_id}
