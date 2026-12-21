FROM node:22
WORKDIR /app
COPY . .
RUN npx tsc
# The image holds dist/main.js only after the build. tsconfig.json says that it comes from src/main.ts.
# => runs src/main.ts
CMD ["node", "dist/main.js"]
