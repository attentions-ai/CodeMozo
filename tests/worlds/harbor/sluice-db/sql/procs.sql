-- Opens a gate: it writes the opening.
CREATE PROCEDURE open_gate(gate int)
LANGUAGE plpgsql
AS $$
BEGIN
    INSERT INTO openings (gate_id, opened_at) VALUES (gate, current_date);  -- => table sql/schema.sql::openings; column sql/schema.sql::openings.gate_id; column sql/schema.sql::openings.opened_at
END;
$$;

CREATE FUNCTION gate_depth(gate int) RETURNS int AS $$
BEGIN
    RETURN (SELECT depth FROM gates WHERE gate_id = gate);  -- => table sql/schema.sql::gates; column sql/schema.sql::gates.depth; column sql/schema.sql::gates.gate_id
END;
$$ LANGUAGE plpgsql;

-- A procedure that calls another one
CREATE PROCEDURE open_all()
LANGUAGE plpgsql
AS $$
BEGIN
    CALL open_gate(1);  -- => call ::open_gate
    CALL open_gate(2);  -- => call ::open_gate
END;
$$;

CALL open_all();  -- => call ::open_all
-- No procedure of this name is defined here: it is the database's own.
CALL pg_sleep_for('1 second');
