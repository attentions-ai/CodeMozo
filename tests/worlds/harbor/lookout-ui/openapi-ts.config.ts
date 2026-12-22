import { defineConfig } from '@hey-api/openapi-ts';

// hey-api writes these clients from the contract of the signals. They are not kept in the repository.
export default defineConfig([
  {
    input: '../signal-api/openapi.yaml',
    output: { path: 'src/client' },
    plugins: ['@hey-api/client-fetch', '@tanstack/react-query'],
  },
  // A class for each tag of the contract
  {
    input: { path: '../signal-api/openapi.yaml' },
    output: 'src/sdk',
    plugins: ['@hey-api/client-fetch', { name: '@hey-api/sdk', asClass: true }],
  },
  // Functions that these settings name, so their names say nothing of the operation
  {
    input: '../signal-api/openapi.yaml',
    output: 'src/named',
    plugins: [{ name: '@hey-api/sdk', methodNameBuilder: (operation) => `fetch${operation.summary}` }],
  },
  // The contract of the tally is written in several files.
  { input: '../tally-api/openapi.yaml', output: 'src/tally' },
]);
