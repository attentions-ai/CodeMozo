package harbor.flag;

import java.util.List;

import org.springframework.graphql.data.method.annotation.Argument;
import org.springframework.graphql.data.method.annotation.MutationMapping;
import org.springframework.graphql.data.method.annotation.QueryMapping;
import org.springframework.graphql.data.method.annotation.SchemaMapping;
import org.springframework.stereotype.Controller;

@Controller
public class FlagController {

    @QueryMapping
    public List<Flag> flags(@Argument Integer first) {  // => ref src/main/java/harbor/flag/Flag.java::Flag; contract src/main/resources/graphql/flags.graphqls::Query.flags
        return List.of();
    }

    // The annotation names the field.
    @QueryMapping("flag")
    public Flag findFlag(@Argument String id) {  // => ref src/main/java/harbor/flag/Flag.java::Flag; contract src/main/resources/graphql/flags.graphqls::Query.flag
        return new Flag();  // => call src/main/java/harbor/flag/Flag.java::Flag
    }

    @MutationMapping(name = "raiseFlag")
    public Flag raise(@Argument String colour) {  // => ref src/main/java/harbor/flag/Flag.java::Flag; contract src/main/resources/graphql/flags.graphqls::Mutation.raiseFlag
        return new Flag();  // => call src/main/java/harbor/flag/Flag.java::Flag
    }

    // The type of the field is the type of the object that the function is given.
    @SchemaMapping
    public Mast mast(Flag flag) {  // => ref src/main/java/harbor/flag/Flag.java::Flag; ref src/main/java/harbor/flag/Mast.java::Mast; contract src/main/resources/graphql/flags.graphqls::Flag.mast
        return new Mast();  // => call src/main/java/harbor/flag/Mast.java::Mast
    }

    @SchemaMapping(typeName = "Flag", field = "signals")
    public List<String> signalsOf(Flag flag) {  // => ref src/main/java/harbor/flag/Flag.java::Flag; contract src/main/resources/graphql/flags.graphqls::Flag.signals
        return List.of();
    }

    @SchemaMapping(typeName = "Mast")
    public List<Flag> flags(Mast mast) {  // => ref src/main/java/harbor/flag/Flag.java::Flag; ref src/main/java/harbor/flag/Mast.java::Mast; contract src/main/resources/graphql/masts.graphqls::Mast.flags
        return List.of();
    }

    // The schema has no such field.
    @QueryMapping
    public List<Flag> lost() {  // => ref src/main/java/harbor/flag/Flag.java::Flag
        return List.of();
    }

    // Not a function of GraphQL
    public List<Mast> masts() {  // => ref src/main/java/harbor/flag/Mast.java::Mast
        return List.of();
    }
}
