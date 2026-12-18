-- The cranes keep their own bookings, in their own database. They are not the bookings of berths.
CREATE TABLE bookings (
    crane_id int,
    day date
);

INSERT INTO bookings (crane_id, day) VALUES (1, current_date);  -- => table ::bookings; column ::bookings.crane_id; column ::bookings.day
