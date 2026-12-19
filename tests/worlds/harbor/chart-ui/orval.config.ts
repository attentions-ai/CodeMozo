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
  // Checks of the answers, which send no call
  checks: {
    input: '../signal-api/openapi.yaml',
    output: { target: './src/checks/signals.ts', client: 'zod' },
  },
  // Functions that these settings name, so their names say nothing of the operation
  beacons: {
    input: '../signal-api/openapi.yaml',
    output: {
      target: './src/beacons/signals.ts',
      override: { operationName: (operation) => `fetch${operation.summary}` },
    },
  },
});
