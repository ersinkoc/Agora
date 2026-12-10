// Settings → About and updates (t-5516 step 8, audit "What is missing"): Agora's version in this window, on the hub and on each machine.
// Versions only: "Up to date" / "An update is ready" waits for ADR-0019 Amendment C (t-5509). A machine's row opens it in Machines, which
// already offers its update (ADR-0019 Amendment A).
import { t } from '../i18n';
import { SettingsBlock, SettingsCard, SystemTile } from '../components/SettingsCard';
import { AGORA_VERSION } from '../plugins/store';
import type { MachineModel } from '../net/view';

export function AboutSettings({ machines, version = AGORA_VERSION }: { machines: readonly MachineModel[]; version?: string }) {
  // The hub's version is the build of the machine that runs it (the machine Machines marks "Hub"); a window that reaches a hub on no
  // machine of its own does not know it, and leaves the row out.
  const hub = machines.find((m) => m.hubLocal && m.build);
  const sorted = [...machines].sort((a, b) => a.name.localeCompare(b.name));
  return (
    <SettingsCard id="about" icon="download" title={t('shell-settings-about')} description={t('shell-settings-about-line')}>
      <ul className="set-list" data-about-versions>
        <li className="set-item" data-about="window">
          <span className="set-item__main">
            <span className="set-item__name">{t('about-window')}</span>
            <span className="set-item__meta"><bdi className="font-mono">{version}</bdi></span>
          </span>
        </li>
        {hub && (
          <li className="set-item" data-about="hub">
            <span className="set-item__main">
              <span className="set-item__name">{t('about-hub')}</span>
              <span className="set-item__meta"><bdi className="font-mono">{hub.build}</bdi><span>{t('about-hub-on', { machine: hub.name })}</span></span>
            </span>
          </li>
        )}
      </ul>
      {sorted.length > 0 && <SettingsBlock><p className="muted m-0">{t('about-machines-desc')}</p></SettingsBlock>}
      {sorted.length > 0 && (
        <ul className="set-list" data-about-machines>
          {sorted.map((m) => (
            <li key={m.id}>
              <a className="set-item" href={`#/machines/${encodeURIComponent(m.id)}`} data-about-machine={m.id}>
                <SystemTile system={m.os} />
                <span className="set-item__main">
                  <span className="set-item__name"><bdi>{m.name}</bdi></span>
                  <span className="set-item__meta">
                    {m.build ? <bdi className="font-mono">{m.build}</bdi> : <span>{t('about-version-unknown')}</span>}
                    {!m.online && <span>{t('machine-offline')}</span>}
                  </span>
                </span>
              </a>
            </li>
          ))}
        </ul>
      )}
    </SettingsCard>
  );
}
