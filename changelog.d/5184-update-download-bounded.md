- `agora update` stops a download once it passes the size the release's signed manifest names (never more than 200 MB), so a release
  host cannot fill the temporary folder, and its temporary folder is private from the moment it is made, whatever the umask (t-5184).
