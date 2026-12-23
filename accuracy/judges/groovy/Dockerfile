# The Groovy judge: the Groovy compiler reads the code up to its canonicalization phase, and its static
# type checker works out what each name means. It writes no classes, never runs Gradle or Maven, and
# never runs the code. Judge.java turns off every global AST transformation, so @Grab downloads
# nothing, and will not load the ASTTest transformation, the one of Groovy that runs code of the file
# it reads. The class path holds only the JDK, Groovy's own jars and the judge. Keep these settings.
# Build: docker build -t codemozo-judge-groovy judges/groovy
FROM eclipse-temurin:21-jdk
RUN apt-get update && apt-get install -y --no-install-recommends curl && rm -rf /var/lib/apt/lists/*
ARG GROOVY=5.1.3
# The jars of Groovy from Maven Central, checked against the checksums beside them. The modules that
# expand code while it is compiled, as macro, ginq and contracts, are left out.
RUN set -e; mkdir /opt/groovy; cd /opt/groovy; \
    for a in groovy groovy-json groovy-xml groovy-sql groovy-templates groovy-nio groovy-datetime \
             groovy-dateutil groovy-yaml groovy-toml groovy-jmx groovy-test groovy-ant groovy-cli-picocli; do \
      base="https://repo1.maven.org/maven2/org/apache/groovy/$a/${GROOVY}/$a-${GROOVY}.jar"; \
      curl -fsSL -o "$a.jar" "$base"; \
      echo "$(curl -fsSL "$base.sha1" | cut -c1-40)  $a.jar" | sha1sum -c -; \
    done
WORKDIR /judge
COPY Judge.java ./
RUN javac -cp "/opt/groovy/*" -d /judge Judge.java
ENTRYPOINT ["java", "-Xmx7g", "-Dgroovy.grape.enable=false", "-cp", "/judge:/opt/groovy/*", "Judge"]
