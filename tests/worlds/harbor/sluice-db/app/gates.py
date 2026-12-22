def open_one(cur, gate):
    cur.execute("CALL open_gate(%s)", [gate])  # => call sql/procs.sql::open_gate
    cur.callproc("open_gate", [gate])  # => call sql/procs.sql::open_gate
    # The name is made when the code runs: nothing is linked.
    cur.callproc("open_" + gate)


def depths(cur):
    cur.execute("SELECT gate_id, depth FROM gates")  # => table sql/schema.sql::gates; column sql/schema.sql::gates.gate_id; column sql/schema.sql::gates.depth
    for row in cur.fetchall():
        print(row["depth"])  # => column sql/schema.sql::gates.depth
    first = cur.fetchone()
    return first["gate_id"]  # => column sql/schema.sql::gates.gate_id


def whole_rows(conn):
    rows = conn.execute("SELECT * FROM gates WHERE depth > 2").fetchall()  # => table sql/schema.sql::gates; column sql/schema.sql::gates.depth
    for row in rows:
        yield row["name"], row.get("depth")  # => column sql/schema.sql::gates.name; column sql/schema.sql::gates.depth
    # No column of the table has this name: the key is something else.
    return rows[0]["colour"]


def not_a_row(cur, payload):
    cur.execute("SELECT gate_id FROM gates")  # => table sql/schema.sql::gates; column sql/schema.sql::gates.gate_id
    # A dict that no query gave is no row, whatever its keys are.
    return payload["depth"], payload.get("name")


def after_another_query(cur):
    cur.execute("SELECT name FROM gates")  # => table sql/schema.sql::gates; column sql/schema.sql::gates.name
    cur.execute("SELECT opened_at FROM openings")  # => table sql/schema.sql::openings; column sql/schema.sql::openings.opened_at
    row = cur.fetchone()
    # The row is of the last query, which gives no `name`.
    return row["opened_at"], row["name"]  # => column sql/schema.sql::openings.opened_at


def in_a_branch(cur, deep):
    if deep:
        cur.execute("SELECT depth FROM gates")  # => table sql/schema.sql::gates; column sql/schema.sql::gates.depth
        inside = cur.fetchone()
        print(inside["depth"])  # => column sql/schema.sql::gates.depth
    else:
        cur.execute("SELECT name FROM gates")  # => table sql/schema.sql::gates; column sql/schema.sql::gates.name
    # After the branch nothing says which query ran.
    row = cur.fetchone()
    return row["depth"], row["name"]


QUERY = "SELECT gate_id FROM gates"  # => table sql/schema.sql::gates; column sql/schema.sql::gates.gate_id


def by_a_variable(cur):
    sql = "SELECT name, depth FROM gates"  # => table sql/schema.sql::gates; column sql/schema.sql::gates.name; column sql/schema.sql::gates.depth
    cur.execute(sql)
    names = [row["name"] for row in cur.fetchall()]
    row = cur.fetchone()
    return names, row["depth"]  # => column sql/schema.sql::gates.depth
