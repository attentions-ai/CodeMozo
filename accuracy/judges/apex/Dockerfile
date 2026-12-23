# The Apex judge: the Apex parser finds the definitions, and apex-ls 6.4.0, Salesforce's own language
# server, says what each call and `new` means. It only reads the code; nothing is deployed or run.
# Build: docker build -t codemozo-judge-apex judges/apex
FROM maven:3.9-eclipse-temurin-21
WORKDIR /judge
COPY pom.xml .
RUN mvn -q dependency:copy-dependencies -DoutputDirectory=/judge/lib -DincludeScope=runtime
COPY Judge.java .
RUN javac -proc:none -cp "lib/*" -d classes Judge.java
ENTRYPOINT ["java", "-Xmx6g", "-cp", "classes:lib/*", "Judge"]
