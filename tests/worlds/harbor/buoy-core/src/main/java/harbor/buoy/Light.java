package harbor.buoy;

import jakarta.persistence.Column;
import jakarta.persistence.Entity;
import jakarta.persistence.Table;
import jakarta.persistence.Transient;

// A JPA entity names its table with @Table.
@Entity
@Table(name = "lights", schema = "buoy")
public class Light {
    private long id;
    private boolean lit;
    // Spring names the column `beam_range`.
    private int beamRange;
    @Column(name = "lit_since")
    private long since;
    @Transient
    private String label;
}
