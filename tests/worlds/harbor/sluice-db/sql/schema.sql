-- The gates of the sluice, and each time that one opened
CREATE TABLE gates (
    gate_id int PRIMARY KEY,
    name text,
    depth int
);

-- The openings are kept in one table for each year. Each of them is a part of `openings`.
CREATE TABLE openings (
    gate_id int,
    opened_at date
) PARTITION BY RANGE (opened_at);

CREATE TABLE openings_2024 PARTITION OF openings FOR VALUES FROM ('2024-01-01') TO ('2025-01-01');  -- => relation ::openings
CREATE TABLE IF NOT EXISTS openings_rest PARTITION OF openings DEFAULT;  -- => relation ::openings

-- SQL that names a part uses the table of that part.
DELETE FROM openings_2024 WHERE gate_id = 1;  -- => table ::openings_2024
