# The Dart judge: the Dart analyzer parses and type-checks only. The judge never runs `dart pub get`
# on the code it reads: it writes the list of the corpus's packages in memory. So no package is
# fetched, and no build hook, builder or other code of the corpus runs.
# Build: docker build -t codemozo-judge-dart judges/dart
FROM dart:3.14.4
WORKDIR /judge
COPY pubspec.yaml pubspec.lock ./
RUN dart pub get
COPY bin ./bin
RUN dart compile exe bin/judge.dart -o /judge/judge
ENTRYPOINT ["/judge/judge"]
