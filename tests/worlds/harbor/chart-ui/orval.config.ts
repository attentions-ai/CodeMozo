import { defineConfig } from 'orval';

// The client of the signals is written from their contract, and is not kept in the repository.
export default defineConfig({
  signals: {
    input: '../signal-api/openapi.yaml',
    output: {
      target: './src/api/signals.ts',
      client: 'react-query',
    },
  },
});
