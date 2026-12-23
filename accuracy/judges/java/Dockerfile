# The Java judge: javac parses and type-checks only. Judge.java gives javac `-proc:none`, so no
# annotation processor of the code it reads ever runs. Keep that option.
# Build: docker build -t codemozo-judge-java judges/java
FROM eclipse-temurin:21-jdk
WORKDIR /judge
COPY Judge.java ./
RUN javac -d /judge Judge.java
ENTRYPOINT ["java", "-Xmx6g", "-cp", "/judge", "Judge"]
