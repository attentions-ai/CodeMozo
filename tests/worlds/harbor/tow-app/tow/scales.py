from django_rq import job


@job("low")
def weigh(ship_id):
    return ship_id


def check(ship_id):
    weigh.delay(ship_id)  # => queue ::weigh
