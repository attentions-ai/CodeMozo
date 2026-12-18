-- The pilots, as the harbor's Postgres keeps them
CREATE TABLE pilots (
    pilot_id serial PRIMARY KEY,
    name text NOT NULL
);

CREATE INDEX pilots_by_name ON pilots (name);  -- => table ::pilots; column ::pilots.name
