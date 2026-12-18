package harbor.buoy;

import jakarta.persistence.Entity;

// Without @Table, the table is named after the class: fog_signal.
@Entity
public class FogSignal {
    private long id;
}
