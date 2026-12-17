from harbor_kit.models.tables import Captain, Ship, Voyage  # => import harbor-kit:harbor_kit/models/tables.py::Captain; import harbor-kit:harbor_kit/models/tables.py::Ship; import harbor-kit:harbor_kit/models/tables.py::Voyage


def name_of(captain: Captain) -> str:  # => ref harbor-kit:harbor_kit/models/tables.py::Captain
    return captain.name


def is_known(ship: Ship) -> bool:  # => ref harbor-kit:harbor_kit/models/tables.py::Ship
    return ship.ship_id > 0


def plan(voyage: Voyage):  # => ref harbor-kit:harbor_kit/models/tables.py::Voyage
    return voyage
