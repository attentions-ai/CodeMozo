from celery import shared_task


@shared_task(name="tow.spare")
def spare(ship_id):
    return ship_id
