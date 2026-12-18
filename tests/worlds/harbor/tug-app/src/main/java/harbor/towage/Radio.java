package harbor.towage;

import harbor.tug.Tug;  // => import tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug

public class Radio {
    public int hail(Tug tug) {  // => ref tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug
        return tug.tow(2) + Tug.of("Echo", 1).tow(1) + Cargoes.weigh(null);  // => call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.of; call tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.tow; call src/main/scala/harbor/towage/Cargoes.scala::Cargoes.weigh
    }

    public String name(Tug tug) {  // => ref tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug
        return tug.name();  // => field tug-kit:src/main/scala/harbor/tug/Tug.scala::Tug.name
    }
}
