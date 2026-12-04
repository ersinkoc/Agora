- Security: a machine following a hub takeover no longer trusts certificates that were added to the new hub's record beside the one
  the owner signed. Such a record is refused, and a machine that already pinned one trusts only the signed certificate (F2415).
