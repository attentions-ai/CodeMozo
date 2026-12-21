import { getManifest, listManifests } from '../api/manifests';  // => import src/api/manifests.ts::getManifest; import src/api/manifests.ts::listManifests

// JavaScript lifts a function to the top of its block, so one written after the `return` still runs.
export function ManifestList({ id }: { id: number }) {
  return id > 0 ? reload(id) : refresh();  // => call ::ManifestList.reload; call ::ManifestList.refresh

  async function refresh() {
    return listManifests();  // => call src/api/manifests.ts::listManifests
  }

  function reload(manifestId: number) {
    return getManifest(manifestId);  // => call src/api/manifests.ts::getManifest
  }
}

// Other code after the `return` never runs.
export function closedManifests() {
  return [];
  listManifests();
}
