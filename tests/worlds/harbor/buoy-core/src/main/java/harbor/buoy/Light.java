package harbor.buoy;

import jakarta.persistence.Entity;
import jakarta.persistence.Table;

// A JPA entity names its table with @Table.
@Entity
@Table(name = "lights", schema = "buoy")
public class Light {
    private long id;
}
