from harbor_kit.models.tables import Captain, Ship, Voyage  # => import harbor-kit:harbor_kit/models/tables.py::Captain; import harbor-kit:harbor_kit/models/tables.py::Ship; import harbor-kit:harbor_kit/models/tables.py::Voyage


def name_of(captain: Captain) -> str:  # => ref harbor-kit:harbor_kit/models/tables.py::Captain
    return captain.name  # => field harbor-kit:harbor_kit/models/tables.py::Captain.name


def is_known(ship: Ship) -> bool:  # => ref harbor-kit:harbor_kit/models/tables.py::Ship
    return ship.ship_id > 0  # => field harbor-kit:harbor_kit/models/tables.py::Ship.ship_id


# cargo uses the models of harbor-kit, so its SQL runs on their tables.
CAPTAIN_OF = "SELECT c.name FROM captain c JOIN ship s ON s.captain_id = c.captain_id WHERE s.ship_id = :ship"  # => table harbor-kit:harbor_kit/models/tables.py::Captain; table harbor-kit:harbor_kit/models/tables.py::Ship


def plan(voyage: Voyage):  # => ref harbor-kit:harbor_kit/models/tables.py::Voyage
    return voyage
