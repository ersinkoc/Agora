- A token in a repository's remote address (`?private_token=…`) no longer becomes part of the project's id that the hub and every
  window see; such a project gets a new id without it once its machines run this release. If a Git remote of yours carried a token
  in its query, that token was sent to the hub and kept in its history: revoke it at your Git provider
