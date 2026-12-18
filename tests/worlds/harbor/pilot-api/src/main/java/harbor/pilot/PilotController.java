package harbor.pilot;

import java.util.List;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RestController;

/** The pilots that board the ships. Its contract is api/swagger.json. */
@RestController
public class PilotController {
    @GetMapping("/v2/pilots/{id}")
    public String pilot(@PathVariable int id) {
        return "";
    }

    @GetMapping("/v2/pilots/{id}/boardings")
    public List<String> boardings(@PathVariable int id) {
        return List.of();
    }
}
