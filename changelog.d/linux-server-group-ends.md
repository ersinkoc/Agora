- On Linux, a shared MCP server's own child processes (such as the real server `npx` starts) now end with its launcher when the
  launcher is killed outright, as on macOS, instead of running on until their input closed
