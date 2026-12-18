-- Berths that nobody has booked today
CREATE VIEW free_berths AS
SELECT b.berth_id, b.name
FROM berths b  -- => table alembic/versions/0001_berths.py::berths
LEFT JOIN bookings k ON k.berth_id = b.berth_id AND k.day = current_date  -- => table alembic/versions/0001_berths.py::bookings
WHERE k.booking_id IS NULL;

CREATE TABLE harbor.tide_log (
    logged_at timestamp,
    berth_id int REFERENCES berths (berth_id),  -- => relation alembic/versions/0001_berths.py::berths
    height real
);

CREATE FUNCTION count_free() RETURNS bigint AS $$
BEGIN
    RETURN (SELECT count(*) FROM free_berths);  -- => table ::free_berths
END;
$$ LANGUAGE plpgsql;

-- The recent rows only: `recent` is a name that the query gives, not a table.
WITH recent AS (
    SELECT * FROM harbor.tide_log WHERE logged_at > now() - interval '1 day'  -- => table ::harbor.tide_log
)
INSERT INTO harbor.tide_log (logged_at, berth_id, height)  -- => table ::harbor.tide_log
SELECT logged_at, berth_id, max(height) FROM recent GROUP BY logged_at, berth_id;
