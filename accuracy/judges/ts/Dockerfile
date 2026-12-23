# The judge for TypeScript and JavaScript: the TypeScript compiler says what each name means. judge.js
# sets `noEmit`, so the compiler writes nothing, and it never runs the code. npm installs only the
# compiler, with install scripts off.
# Build: docker build -t codemozo-judge-ts judges/ts
FROM node:22-slim
WORKDIR /judge
COPY package.json package-lock.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY judge.js ./
ENTRYPOINT ["node", "/judge/judge.js"]
