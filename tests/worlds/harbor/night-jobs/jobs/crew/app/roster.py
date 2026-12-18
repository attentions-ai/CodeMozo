"""Night jobs that keep the roster. They run SQL on the tables of harbor-kit's models.

Inside SQL, the marks are in an SQL comment."""

from harbor_kit.models.crew import Sailor  # => import harbor-kit:harbor_kit/models/crew.py::Sailor

ROSTER = """
SELECT s.sailor_id, s.berth, made_at  --  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.sailor_id; column harbor-kit:harbor_kit/models/crew.py::Sailor.berth_code; column harbor-kit:harbor_kit/models/crew.py::Stamped.made_at
FROM sailors s  --  # => table harbor-kit:harbor_kit/models/crew.py::Sailor
WHERE s.rank = %(rank)s  --  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.rank
"""


def move(schema, sailor, berth):
    # The code fills in the schema, and the table is the same.
    return f"UPDATE {schema}.sailors SET berth = %s WHERE sailor_id = %s", (berth, sailor)  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.berth_code; column harbor-kit:harbor_kit/models/crew.py::Sailor.sailor_id; table harbor-kit:harbor_kit/models/crew.py::Sailor


def sign_on(berth, rank):
    return "INSERT INTO sailors (berth, rank) VALUES (%s, %s)", (berth, rank)  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.berth_code; column harbor-kit:harbor_kit/models/crew.py::Sailor.rank; table harbor-kit:harbor_kit/models/crew.py::Sailor


# Both tables have `made_at`, so which one is not known. `USING` names the column of both.
CREWED = "SELECT name, made_at FROM vessels JOIN sailors USING (vessel_id)"  # ?? column harbor-kit:harbor_kit/models/crew.py::Sailor.vessel_id; column harbor-kit:harbor_kit/models/crew.py::Vessel.name; column harbor-kit:harbor_kit/models/crew.py::Vessel.vessel_id; table harbor-kit:harbor_kit/models/crew.py::Sailor; table harbor-kit:harbor_kit/models/crew.py::Vessel

# A column without its table is in the innermost query that has it.
MATES = "SELECT name FROM vessels v WHERE EXISTS (SELECT 1 FROM sailors s WHERE s.vessel_id = v.vessel_id AND rank = 'mate')"  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.rank; column harbor-kit:harbor_kit/models/crew.py::Sailor.vessel_id; column harbor-kit:harbor_kit/models/crew.py::Vessel.name; column harbor-kit:harbor_kit/models/crew.py::Vessel.vessel_id; table harbor-kit:harbor_kit/models/crew.py::Sailor; table harbor-kit:harbor_kit/models/crew.py::Vessel

# `n` is a name that the subquery gives, not a column.
BIGGEST = "SELECT n FROM (SELECT vessel_id, count(*) AS n FROM sailors GROUP BY vessel_id) c ORDER BY n DESC"  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.vessel_id; table harbor-kit:harbor_kit/models/crew.py::Sailor

# No table has this column, and nothing is said about it.
SHOES = "SELECT shoe_size FROM sailors"  # => table harbor-kit:harbor_kit/models/crew.py::Sailor


# The temporary table has the columns of its query, which are not known: `vessel_id` is not the
# column of `sailors` around it.
LEAVERS = """
CREATE TEMP TABLE leavers AS SELECT vessel_id FROM vessels WHERE name = 'gone';  --  # => column harbor-kit:harbor_kit/models/crew.py::Vessel.name; column harbor-kit:harbor_kit/models/crew.py::Vessel.vessel_id; table harbor-kit:harbor_kit/models/crew.py::Vessel
DELETE FROM sailors WHERE vessel_id IN (SELECT vessel_id FROM leavers);  --  # => column harbor-kit:harbor_kit/models/crew.py::Sailor.vessel_id; table harbor-kit:harbor_kit/models/crew.py::Sailor; table ::leavers
SELECT reason FROM leavers;  --  # => table ::leavers
"""

def first(rows: list[Sailor]) -> Sailor:  # => ref harbor-kit:harbor_kit/models/crew.py::Sailor
    return rows[0]
