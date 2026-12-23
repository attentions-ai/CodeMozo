# The Scala judge: the Scala 2.13 compiler type-checks the Scala code, with the Java sources beside it.
# It stops after the typer (-Ystop-after:typer), expands no macros (-Ymacro-expand:none), loads no
# compiler plugins, never runs sbt or Mill, and never runs the code. Its class path holds only the
# Scala library.
# Build: docker build -t codemozo-judge-scala judges/scala
FROM eclipse-temurin:21-jdk
RUN apt-get update && apt-get install -y --no-install-recommends curl && rm -rf /var/lib/apt/lists/*
ARG SCALA=2.13.16
# The three jars of the compiler from Maven Central, checked against the checksums beside them
RUN set -e; mkdir /opt/scala; cd /opt/scala; \
    for a in scala-library scala-reflect scala-compiler; do \
      base="https://repo1.maven.org/maven2/org/scala-lang/$a/${SCALA}/$a-${SCALA}.jar"; \
      curl -fsSL -o "$a.jar" "$base"; \
      echo "$(curl -fsSL "$base.sha1" | cut -c1-40)  $a.jar" | sha1sum -c -; \
    done
WORKDIR /judge
COPY Judge.scala ./
RUN mkdir classes && java -cp "/opt/scala/*" scala.tools.nsc.Main -usejavacp -nowarn -d classes Judge.scala
ENTRYPOINT ["java", "-Xmx7g", "-cp", "/judge/classes:/opt/scala/*", "Judge"]
