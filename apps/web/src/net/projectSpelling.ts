// t-11601: the spelling fold of a project id, on its own so net/projectIds (which adds repository moves, ADR-0189) and
// terminal/typingGrant (which compares through both) import it without importing each other.
// ADR-0115: a project id on a host that ignores case (crates/agora-core/src/project.rs `CASE_INSENSITIVE_HOSTS`) may be signed in
// another case, or with a `.git` the machine drops; the machine folds those before it compares (`fold_project_id`), and any other id
// is compared as it is.
const CASE_INSENSITIVE_HOSTS = ['github.com', 'gitlab.com', 'bitbucket.org', 'codeberg.org'];

export function foldProjectSpelling(id: string): string {
  const hash = id.lastIndexOf('#');
  if (hash < 0) return id;
  const remote = id.slice(0, hash);
  const slash = remote.indexOf('/');
  if (slash < 0) return id;
  const host = remote.slice(0, slash);
  if (!CASE_INSENSITIVE_HOSTS.includes(host)) return id;
  // ASCII only, as the machine's `to_ascii_lowercase`: another letter keeps its case there, so it keeps it here.
  let path = remote.slice(slash + 1).replace(/[A-Z]/g, (c) => c.toLowerCase());
  if (path.endsWith('.git')) path = path.slice(0, -4);
  return `${host}/${path}${id.slice(hash)}`;
}
