- **The installer checks every step of a download made with wget.** Where there is no curl, `install.sh` now follows redirects one by
  one, over https only and at most five. A wget that cannot show its redirects, such as busybox's on Alpine Linux, was used until now;
  the installer now stops and asks you to install curl (t-13973).
