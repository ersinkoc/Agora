// Where you're signed in (ADR-0067 rung 5): this person's own sessions at the hub, each with how and from where it signed in, and
// Sign out for any but this window's (Lock ends this one). An ended session's windows close at their next check.
import { useCallback, useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { SessionInfo, SignedIn } from '../net/session';
import { when } from '../net/time';
import { Icon } from './Icon';
import { Button, Pill } from './kit';
import { SettingsCard, SystemTile } from './SettingsCard';
import { PublicNames } from '../net/wayIn';

// `<way> <address> <browser>`, as the hub keeps it; an older session has none.
export function originParts(origin: string): { way: string; address: string; browser: string } {
  const [way = '', address = '', ...rest] = origin.split(' ');
  return { way, address: address === '-' ? '' : address, browser: rest.join(' ') };
}

// The hub names a browser and a system with a fixed set of words (`agent_summary` in crates/agora-hub/src/password.rs); proper names
// are not translated. Anything else is shown as it came, its hidden characters made visible.
const BROWSERS: Record<string, string> = { edge: 'Edge', opera: 'Opera', firefox: 'Firefox', chrome: 'Chrome', safari: 'Safari', curl: 'curl' };
const SYSTEMS: Record<string, string> = { android: 'Android', ios: 'iOS', windows: 'Windows', macos: 'macOS', chromeos: 'ChromeOS', linux: 'Linux' };

export function browserName(summary: string): string {
  if (!summary) return t('sessions-unknown-browser');
  const [b = '', sys = ''] = summary.split('/');
  const browser = BROWSERS[b] ?? (b === 'other' ? t('sessions-other-browser') : visible(b));
  const system = SYSTEMS[sys] ?? (sys === 'other' || !sys ? '' : visible(sys));
  if (b === 'terminal') return system ? t('sessions-terminal-system', { system }) : t('sessions-terminal');
  return system ? t('sessions-browser-on', { browser, system }) : browser;
}

export function SignedInSettings({ load, end, now: fixedNow }: {
  load: () => Promise<SignedIn | undefined>;
  end: (id: string) => Promise<'ok' | 'gone' | 'failed' | 'unanswered'>;
  now?: number;
}) {
  const [sessions, setSessions] = useState<SessionInfo[]>();
  const [failed, setFailed] = useState(false);
  const [ending, setEnding] = useState<string>();
  // The session whose Sign out did not go: refused (`failed`), or with no answer (`unanswered`: it may be signed out already).
  const [endFailed, setEndFailed] = useState<{ id: string; how: 'failed' | 'unanswered' }>();
  // An answer for an earlier load, or after the card is gone, changes nothing; one Sign out at a time.
  const loadGen = useRef(0);
  const endGen = useRef(0);
  const busy = useRef(false);
  const refresh = useCallback(() => {
    const mine = ++loadGen.current;
    void load().then(
      (r) => { if (loadGen.current === mine) { setFailed(!r); if (r) setSessions(r.sessions); } },
      () => { if (loadGen.current === mine) setFailed(true); },
    );
  }, [load]);
  useEffect(() => { refresh(); }, [refresh]);
  useEffect(() => () => { loadGen.current++; endGen.current++; busy.current = false; }, []);
  const signOut = (s: SessionInfo) => {
    if (busy.current) return;
    busy.current = true;
    setEnding(s.id);
    setEndFailed(undefined);
    const mine = endGen.current;
    void end(s.id).then(
      (r) => {
        if (endGen.current !== mine) return;
        busy.current = false;
        setEnding(undefined);
        if (r === 'failed' || r === 'unanswered') setEndFailed({ id: s.id, how: r });
        refresh();
      },
      () => { if (endGen.current === mine) { busy.current = false; setEnding(undefined); setEndFailed({ id: s.id, how: 'failed' }); } },
    );
  };
  const now = fixedNow ?? Date.now();
  return (
    <SettingsCard id="sessions" icon="globe" title={t('sessions-title')} description={t('sessions-desc')}
      end={sessions ? <Pill>{t('sessions-count', { count: sessions.length })}</Pill> : undefined}>
      {failed && !sessions && <p role="alert" className="set-item__alert">{t('sessions-load-failed')}</p>}
      {sessions && (
        <ul className="set-list" data-sessions={sessions.length}>
          {sessions.map((s) => {
            const o = originParts(s.origin);
            const name = browserName(o.browser);
            return (
              <li key={s.id} className="set-item" data-session={s.id}>
                <SystemTile system={o.browser} />
                <span className="set-item__main">
                  <span className="set-item__name"><bdi>{name}</bdi></span>
                  <span className="set-item__meta">
                    {o.address && <span className="mono"><bdi>{visible(o.address)}</bdi></span>}
                    <span>{t('sessions-signed-in', { when: when(s.createdMs, now) })}</span>
                    {o.way === 'passkey' && <span>{t('sessions-way-passkey')}</span>}
                  </span>
                </span>
                <span className="set-item__end">
                  {s.current
                    ? <Pill tone="finished" icon={<Icon name="check" className="size-3" />}>{t('sessions-this-window')}</Pill>
                    : (
                      <Button variant="danger-ghost" size="sm" aria-label={t('sessions-sign-out-named', { name })} disabled={ending !== undefined} onClick={() => signOut(s)}>
                        {t('sessions-sign-out')}
                      </Button>
                    )}
                </span>
                {endFailed?.id === s.id && (endFailed.how === 'unanswered'
                  ? <p role="status" className="set-item__alert set-item__alert--lost">{t('sessions-sign-out-lost')}</p>
                  : <p role="alert" className="set-item__alert">{t('sessions-sign-out-failed')}</p>)}
              </li>
            );
          })}
        </ul>
      )}
    </SettingsCard>
  );
}

// ADR-0067 rung 4: the public names the hub is reachable at, provided once by App for every screen of a signed-in window.
export { PublicNames };

// ADR-0067 rung 4: while the hub is reachable at a public name, every window says so on every screen (Home's status line, the
// header of Settings, Machines, the audit trail, the catalog and a focused agent, the top of every phone screen), and leads to where
// the person is signed in.
// `bar`: an item of the desktop's status line; `row`: a row of its own on the phone. Not amber (that means only "needs you", ADR-0102):
// plain ink, the globe in the danger role.
export function PublicReach({ names: given, variant }: { names?: readonly string[]; variant: 'bar' | 'row' }) {
  const shared = useContext(PublicNames);
  const names = given ?? shared;
  if (names.length === 0) return null;
  const text = t('public-reachable', { names: names.map(visible).join(', ') });
  return variant === 'bar'
    ? (
      <a href="#/device/sessions" className="inline-flex min-w-0 items-center gap-1.5 text-ink hover:underline" title={t('public-reachable-hint')} data-public-reach>
        <Icon name="globe" className="size-3 flex-none text-danger" /><span className="truncate"><bdi>{text}</bdi></span>
      </a>
    )
    : (
      <a href="#/device/sessions" role="status" className="phone-link text-ink" data-public-reach>
        <Icon name="globe" className="size-4 flex-none text-danger" /><span className="min-w-0 flex-1"><bdi>{text}</bdi></span>
      </a>
    );
}
