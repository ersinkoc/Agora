- The install scripts now install the desktop app by default where the release has one (Linux x86_64 AppImage, Apple-silicon macOS,
  Windows). It is checked as before and never installed as root, and a Linux machine with no graphical session leaves it out with one
  line. `--no-desktop` / `-NoDesktop` installs the program alone (ADR-0048 Amendment H).
