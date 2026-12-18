"""Which cranes are booked. The cranes define their own bookings table."""

TODAY = "SELECT crane_id FROM bookings WHERE day = current_date"  # => table db/schema.sql::bookings; column db/schema.sql::bookings.crane_id; column db/schema.sql::bookings.day
