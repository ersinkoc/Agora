- The window's page may open WebSockets only to the address it was opened at (`connect-src`), not to any host, when the hub is reached
  by a name or address that is not a loopback one; behind a proxy that keeps `localhost` as the Host, and in the desktop app, the policy
  stays as it was.
