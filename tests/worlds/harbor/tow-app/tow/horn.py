import dramatiq


@dramatiq.actor
def sound(ship_id):
    return ship_id


def quiet(ship_id):
    return ship_id


def warn(ship_id):
    sound.send(ship_id)  # => queue ::sound
    sound.send_with_options(args=(ship_id,), delay=10)  # => queue ::sound
    quiet.send(ship_id)  # => ref ::quiet
