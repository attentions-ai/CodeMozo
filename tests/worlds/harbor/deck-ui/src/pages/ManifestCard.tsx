import { getManifest, Manifest } from '../api/manifests';  // => import src/api/manifests.ts::Manifest; import src/api/manifests.ts::getManifest

export function isOpen(manifest: Manifest): boolean {  // => ref src/api/manifests.ts::Manifest
  return manifest.status !== 'CLOSED';  // => field src/api/manifests.ts::Manifest.status
}

export async function load(id: number) {
  return isOpen(await getManifest(id));  // => call src/api/manifests.ts::getManifest; call ::isOpen
}
