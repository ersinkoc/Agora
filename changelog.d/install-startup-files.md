- The installer no longer makes a `~/.bash_profile` on macOS that keeps bash from reading your own `~/.profile` or `~/.bash_login`: it
  adds its line to the file your terminal already reads. If an earlier installer did this, running the installer again repairs it.
  If you only update, add this line to `~/.bash_profile` yourself: `[ ! -r ~/.profile ] || . ~/.profile`.
- When a shell startup file cannot be written, the installer now shows the line to add yourself instead of saying it was added. A folder
  you cannot write to is refused before anything is downloaded.
