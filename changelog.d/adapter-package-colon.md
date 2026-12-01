- `agora adapter install` refuses a package with a file name that holds a colon. On Windows such a name (`C:/...`, `C:x`) is a drive,
  so the file would have been written outside the adapter's folder; a stream name (`run:s`) is refused too.
