- On Windows, a confined agent's git can fetch and clone over HTTPS: the git settings Agora writes for it use Git's own OpenSSL (and
  Git's certificate list) instead of Windows' TLS, which refuses sandboxed programs. Other programs that use Windows' TLS, such as
  `curl.exe`, still cannot reach HTTPS sites from a sandbox (t-2847).
