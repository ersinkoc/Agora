- `agora adapter install` and `agora adapter update` no longer follow a redirect from an HTTPS registry to an HTTP address. Another HTTPS host
  is still followed, at most five times in a row. A registry on this machine over HTTP may redirect only to HTTPS.
