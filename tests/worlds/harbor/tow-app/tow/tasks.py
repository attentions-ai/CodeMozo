from celery import shared_task

from tow.celery import app  # => import tow/celery.py::app


@shared_task
def haul(ship_id):
    return ship_id


@app.task(name="tow.release")  # => ref tow/celery.py::app
def release(ship_id):
    return ship_id


@shared_task(bind=True, name="tow.moor")
def moor(self, ship_id):
    return ship_id


@shared_task(name="tow.spare")
def spare(ship_id):
    return ship_id


# No task: nothing puts it in a queue.
def plain(ship_id):
    return ship_id
