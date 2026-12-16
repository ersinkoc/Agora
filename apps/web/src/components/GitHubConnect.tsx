// ADR-0172 build step 3 (t-6009): on the project's empty GitHub tab, the owner's "Connect with <machine>'s GitHub login". Each machine
// of the project that offers it is asked for a plan when the tab opens; the list shows the repository each would read and who can
// read its titles, or why it cannot (its words from errors.ftl). Connect signs that machine, project and repository and sends it; the
// machine checks everything again before it writes. A machine whose folder has no `origin` at all is left out.
import { useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora.js';
import { t } from '../i18n';
import type { Device } from '../net/approval';
import { errorText } from '../net/errorText';
import { quietRefusal, signGitHubConnect, type PlanAnswer } from '../net/githubConnect';
import { CommandError, type CommandBody } from '../net/live';
import type { MachineModel } from '../net/view';
import { Button } from './kit';

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

const refusalOf = (error: unknown) => error instanceof CommandError
  ? { code: error.code, params: error.params } : { code: 'internal', params: {} };

// A plan asked again within the machine's 10 s per repository is refused before `gh` runs; that says only "a moment".
const reason = (code: string, params: Record<string, string>) =>
  code === 'rate_limited' ? t('github-connect-limited') : errorText(code, params) ?? t('github-connect-failed');

export function GitHubConnect({ projectId, machines, command, device, onConnected, onOffer }: {
  projectId: string;
  machines: readonly MachineModel[];
  command: Command;
  device: Device;
  onConnected: () => void;
  onOffer?: (offers: boolean) => void;
}) {
  const [answers, setAnswers] = useState<PlanAnswer[]>([]);
  const [round, setRound] = useState(0);
  const [sending, setSending] = useState<string>();
  const [failure, setFailure] = useState<{ node: string; text: string }>();
  const ids = machines.map((m) => m.id).join('\n');
  const generation = useRef(0);
  const sendingRef = useRef(false);
  useEffect(() => () => { sendingRef.current = false; }, [ids, projectId, round]);
  // Whether a row offers Connect now: the empty state above then says how in one line (the list says the rest).
  const offers = answers.some((a) => a.state === 'ready');
  useEffect(() => { onOffer?.(offers); }, [offers, onOffer]);
  useEffect(() => () => onOffer?.(false), [onOffer]);
  useEffect(() => {
    const token = ++generation.current;
    sendingRef.current = false;
    setSending(undefined);
    const nodes = ids ? ids.split('\n') : [];
    setAnswers(nodes.map((node) => ({ node, state: 'asking' })));
    setFailure(undefined);
    const put = (a: PlanAnswer) => { if (generation.current === token) setAnswers((all) => all.map((x) => (x.node === a.node ? a : x))); };
    for (const node of nodes) {
      void command(node, { projectGithubConnectPlan: { projectId } }).then(
        (ok) => {
          const plan = ok.projectGithubConnectPlan;
          if (plan?.repository) put({ node, state: 'ready', repository: plan.repository, private: !!plan.private });
          else put({ node, state: 'refused', code: 'internal', params: {} });
        },
        (error: unknown) => put({ node, state: 'refused', ...refusalOf(error) }),
      );
    }
    return () => { generation.current++; };
  }, [command, ids, projectId, round]);

  const connect = async (node: string, repository: string) => {
    if (sendingRef.current) return;
    sendingRef.current = true;
    const token = generation.current;
    setSending(node);
    setFailure(undefined);
    try {
      const authorization = await signGitHubConnect(device, node, projectId, repository);
      if (generation.current !== token) return;
      await command(node, { projectGithubConnect: { projectId, repository, authorization } });
      if (generation.current === token) onConnected();
    } catch (error) {
      const r = refusalOf(error);
      if (generation.current === token) setFailure({ node, text: reason(r.code, r.params) });
    } finally {
      if (generation.current === token) {
        sendingRef.current = false;
        setSending(undefined);
      }
    }
  };

  const shown = answers.filter((a) => !quietRefusal(a));
  const nameOf = (node: string) => machines.find((m) => m.id === node)?.name ?? node;
  const asking = answers.some((a) => a.state === 'asking');
  const limited = answers.some((a) => a.state === 'refused' && a.code === 'rate_limited');
  if (!asking && shown.length === 0) return null;
  return <section className="kit-card grid w-full max-w-xl gap-3 p-4" aria-labelledby="github-connect-title" data-github-connect="">
    <div className="grid gap-1">
      <h3 id="github-connect-title" className="m-0 text-sm font-semibold normal-case tracking-normal">{t('github-connect-title')}</h3>
      <p className="m-0 text-xs text-muted">{t('github-connect-line')}</p>
    </div>
    <ul className="m-0 grid list-none gap-2 p-0">
      {shown.map((a) => <li key={a.node} className="flex flex-wrap items-center justify-between gap-2" data-github-connect-machine={a.node}>
        <span className="grid min-w-0 gap-0.5">
          <bdi className="font-medium">{nameOf(a.node)}</bdi>
          {a.state === 'asking' && <span className="text-xs text-muted" role="status">{t('github-connect-asking')}</span>}
          {a.state === 'ready' && <span className="text-xs text-muted">
            <bdi className="font-mono">{a.repository}</bdi> · {t(a.private ? 'github-connect-private' : 'github-connect-public')}
          </span>}
          {a.state === 'refused' && <span className="text-xs text-muted">{reason(a.code, a.params)}</span>}
          {failure?.node === a.node && <span className="text-xs text-danger" role="alert">{failure.text}</span>}
        </span>
        {a.state === 'ready' && <Button size="sm" disabled={!!sending} aria-busy={sending === a.node || undefined}
          onClick={() => void connect(a.node, a.repository)}>{t('github-connect-with', { machine: nameOf(a.node) })}</Button>}
      </li>)}
    </ul>
    {limited && !asking && <div><Button size="sm" variant="ghost" onClick={() => setRound((r) => r + 1)}>{t('github-connect-again')}</Button></div>}
  </section>;
}
