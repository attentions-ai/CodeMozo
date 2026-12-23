# The Kotlin judge: the front end of the Kotlin compiler 2.1.21 type-checks the Kotlin code, with the
# Java sources beside it. It never runs Gradle or annotation processors, and never runs the code.
# Build: docker build -t codemozo-judge-kotlin judges/kotlin
FROM eclipse-temurin:21-jdk
RUN apt-get update && apt-get install -y --no-install-recommends unzip curl && rm -rf /var/lib/apt/lists/*
ARG KOTLIN=2.1.21
RUN curl -fsSL -o /tmp/k.zip https://github.com/JetBrains/kotlin/releases/download/v${KOTLIN}/kotlin-compiler-${KOTLIN}.zip \
 && unzip -q /tmp/k.zip -d /opt && rm /tmp/k.zip
ENV PATH=/opt/kotlinc/bin:$PATH
WORKDIR /judge
COPY Judge.kt ./
RUN kotlinc Judge.kt -cp /opt/kotlinc/lib/kotlin-compiler.jar -d /judge/judge.jar 2>&1 | grep -v "^warning" ; test -f /judge/judge.jar
ENTRYPOINT ["java", "-Xmx10g", "-cp", "/judge/judge.jar:/opt/kotlinc/lib/*", "JudgeKt"]
