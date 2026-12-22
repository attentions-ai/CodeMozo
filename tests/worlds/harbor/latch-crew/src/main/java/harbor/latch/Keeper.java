package harbor.latch;

import java.lang.reflect.Method;

public class Keeper {
    public Object byName() throws Exception {
        Method close = Class.forName("harbor.latch.Hasp").getMethod("close");  // => ref src/main/java/harbor/latch/Hasp.java::Hasp; ref src/main/java/harbor/latch/Hasp.java::Hasp.close
        // The type that is written, `Class<?>`, does not say which class it is, so `getMethod` on
        // the variable is not followed.
        Class<?> found = Class.forName("harbor.latch.Hasp");  // => ref src/main/java/harbor/latch/Hasp.java::Hasp
        found.getMethod("close");
        return close;
    }

    public Object byClass() throws Exception {
        Hasp.class.getDeclaredField("weight");  // => ref src/main/java/harbor/latch/Hasp.java::Hasp; ref src/main/java/harbor/latch/Hasp.java::Hasp.weight
        return Hasp.class.getDeclaredMethod("close");  // => ref src/main/java/harbor/latch/Hasp.java::Hasp; ref src/main/java/harbor/latch/Hasp.java::Hasp.close
    }

    // The name of the class is made when the code runs.
    public Object any(String name) throws Exception {
        return Class.forName("harbor.latch." + name);  // ??
    }

    // The name of the method is made when the code runs.
    public Object anyMethod(String name) throws Exception {
        return Hasp.class.getMethod(name);  // => ref src/main/java/harbor/latch/Hasp.java::Hasp; ??
    }

    // A class that is not in the code is no link and no unknown.
    public Object far() throws Exception {
        return Class.forName("java.util.ArrayList");
    }
}
