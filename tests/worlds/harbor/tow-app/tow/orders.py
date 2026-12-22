from tow.celery import app  # => import tow/celery.py::app
from tow.tasks import haul, moor, plain, release  # => import tow/tasks.py::haul; import tow/tasks.py::moor; import tow/tasks.py::plain; import tow/tasks.py::release

RELEASE = "tow.release"


def start(ship_id):
    haul.delay(ship_id)  # => queue tow/tasks.py::haul
    release.apply_async(args=[ship_id], countdown=5)  # => queue tow/tasks.py::release
    moor.s(ship_id).apply_async()  # => queue tow/tasks.py::moor
    # A function that is no task has no `delay` of Celery.
    plain.delay(ship_id)  # => ref tow/tasks.py::plain


def start_by_name(ship_id):
    # The name of a task is the path of its function, unless its mark gives another.
    app.send_task("tow.tasks.haul", args=[ship_id])  # => queue tow/tasks.py::haul; ref tow/celery.py::app
    app.send_task(RELEASE, args=[ship_id])  # => queue tow/tasks.py::release; ref tow/celery.py::app; ref ::RELEASE
    # `release` has another name, so its path names no task.
    app.send_task("tow.tasks.release")  # => ref tow/celery.py::app
    app.send_task("tow.tasks.plain")  # => ref tow/celery.py::app
    # Nobody here has a task of this name: it is somebody else's.
    app.send_task("tide.rise")  # => ref tow/celery.py::app
    # Two repositories name a task `tow.spare`: the one of this repository is meant.
    app.send_task("tow.spare")  # => queue tow/tasks.py::spare; ref tow/celery.py::app


def start_any(name, ship_id):
    # The name is made when the code runs.
    app.send_task(name, args=[ship_id])  # => ref tow/celery.py::app ??
    app.send_task("tow." + name)  # => ref tow/celery.py::app ??


# A variable of the function is no constant: the code can give it another name on the way.
def release_some(kind):
    name = "tow." + kind
    if kind == "all":
        name = "tow.release"
    app.send_task(name)  # => ref tow/celery.py::app ??
