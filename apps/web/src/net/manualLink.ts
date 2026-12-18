// Help: the manual of this release (t-10730). Each release carries its manual as a static site, `manual-<version>.zip`, among the files
// of its release page (scripts/build-manual-site.mjs, release.yml). Help opens that page for the version of the hub the window talks to,
// so the manual a person reads is the one of the Agora they run; a version that names no release (a development build) opens the
// newest release's page. When the repository moves, or the manual gets a site of its own, `RELEASES_ADDRESS` is the one line to change.
export const RELEASES_ADDRESS = 'https://github.com/ersinkoc/Agora/releases';

const RELEASE_VERSION = /^\d+\.\d+\.\d+(-preview\.\d+)?$/;

/** The address of the manual's release page for `version` (the hub's), or of the newest release when `version` is no release. */
export function manualAddress(version?: string): string {
  return version && RELEASE_VERSION.test(version) ? `${RELEASES_ADDRESS}/tag/v${version}` : `${RELEASES_ADDRESS}/latest`;
}
