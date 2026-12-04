- A hub listening on a link-local IPv6 address with its interface (such as `[fe80::1%2]:7443`) is now reached by its own machine and
  by the addresses of a hub record: the URL writes the interface as `%25` (RFC 6874), and the machine dials that very interface.
