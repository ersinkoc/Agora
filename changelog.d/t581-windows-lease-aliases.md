- A lease can no longer be taken on a Windows alias of a file name (a trailing dot or space, a `:` stream such as `a.rs::$DATA`,
  or an 8.3 short name such as `LONGFI~1.TXT`), so two agents cannot hold one file under two spellings. Such a path is refused
  as one that cannot be locked, on every machine; a real file whose name Windows reads two ways (`notes~2.md`, `12:00.log`) is
  leased through its folder (t-581).
