- From 0.3.63 each release publishes a signed list of its desktop installers, `agora-desktop-manifest.json`, and `install.sh --desktop`
  and `install.ps1 -Desktop` check the installer against it before anything changes, so an older installer can no longer be passed off
  as a newer release's, on Linux too (ADR-0019 Amendment B).
