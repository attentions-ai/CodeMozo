"use strict";

// The data of the page is packed, because the map of a large project is hundreds of megabytes as
// text. The browser unpacks it by itself, without the network.

/** The data from its packed form: JSON, made small with zlib and written as base64 */
async function unpack(text) {
  const bytes = Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate"))).json();
}
