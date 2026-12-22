from celery import Celery

queue = Celery("desk")


def ask(ship_id):
    # Another repository has the task. Nothing says that both use one broker, so it is likely.
    queue.send_task("tow.release", args=[ship_id])  # => queue tow-app:tow/tasks.py::release; ref ::queue
    queue.send_task("tow.tasks.haul", args=[ship_id])  # => queue tow-app:tow/tasks.py::haul; ref ::queue
    # Not the path that its repository imports it by.
    queue.send_task("tasks.haul", args=[ship_id])  # => ref ::queue
    # Two other repositories have a task of this name.
    queue.send_task("tow.spare", args=[ship_id])  # => ref ::queue ??
