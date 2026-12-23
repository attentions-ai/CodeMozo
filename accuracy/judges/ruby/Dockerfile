# The Ruby judge: Ruby's own parser (Prism) finds the definitions, and Sorbet's language server says
# what each name means. Sorbet only reads the code; no Ruby code of the corpus is loaded or run.
# Build: docker build -t codemozo-judge-ruby judges/ruby
FROM ruby:3.4-slim
RUN gem install sorbet-static --no-document
WORKDIR /judge
COPY judge.rb ./
ENTRYPOINT ["ruby", "/judge/judge.rb"]
