import { useEffect, useId } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible, type MachineModel } from '../net/view';
import { Icon, type IconName } from '../components/Icon';
import { markOffersListed, moreOfferKey, useMoreNews } from './moreNews';
import { MORE_ROWS } from '../net/openUrl';
import { PHONE_AGENTS, PHONE_DETAILS, PHONE_OFFICE } from './nav';
import { changedFolders } from '../net/paneTools';
import { usePlanFact } from '../shell/places/usage';

export function PhoneMore({ agents, machines, onStart, onLock, onPreview, previewUnseen, onOpen }: {
  agents: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  // t-11886: an offer's row brings its agent.
  onOpen?: (id: string) => void;
  onStart?: () => void;
  onLock?: () => void;
  onPreview?: () => void;
  // Whether the preview has something this person has not looked at yet (its notice's "new").
  previewUnseen?: boolean;
}) {
  const files = changedFolders(agents).reduce((n, a) => n + (a.filesChanged ?? 0), 0);
  const plan = usePlanFact({ fleet: agents, machines });
  // t-11886 (ADR-0196 (C), as the window's More ⋯): an agent that asked to open an address, newest first, MORE_ROWS of them and a row
  // counting the rest, which opens Agents. A row is the agent's name and its host; the sentence is its name. It brings the agent, whose
  // line has Open: More never opens an address. Seeing More lists them, so the ⋯ link's dot goes out while the rows stay.
  const { waiting } = useMoreNews();
  const offersHead = useId();
  useEffect(() => { markOffersListed(); }, [waiting]);
  const offerRows = waiting.slice(0, MORE_ROWS);
  const offersPast = waiting.length - offerRows.length;
  const offerRow = (o: (typeof waiting)[number]) => {
    const name = visible(agents.find((a) => a.id === o.agentId)?.name ?? o.agentId);
    const sentence = t('open-url-more-row', { agent: name, address: o.host });
    return <li key={moreOfferKey(o)}>
      <button type="button" className="phone-row" onClick={() => onOpen?.(o.agentId)} aria-label={sentence} title={sentence} data-more-row data-more-offer>
        <Icon name="globe" className="size-5 flex-none text-muted" />
        <span className="min-w-0 flex-1"><b className="block truncate font-medium text-ink"><bdi>{name}</bdi></b><span className="block truncate text-caption text-muted" data-more-fact><bdi>{o.host}</bdi></span></span>
        <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
      </button>
    </li>;
  };
  const row = (icon: IconName, label: string, fact: string | undefined, to: string | (() => void)) => {
    const body = <>
      <Icon name={icon} className="size-5 flex-none text-muted" />
      <span className="min-w-0 flex-1"><b className="block truncate font-medium text-ink">{label}</b>{fact && <span className="block truncate text-caption text-muted" data-more-fact>{fact}</span>}</span>
      <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
    </>;
    return <li key={label}>{typeof to === 'string'
      ? <a className="phone-row" href={to} data-more-row>{body}</a>
      : <button type="button" className="phone-row" onClick={to} data-more-row>{body}</button>}</li>;
  };
  // agent-272's M1: the offers are a list of their own under a heading, after the places, so an agent asking does not read as one more
  // place; Lock stays last. With no offer waiting, More is one list as before.
  const offered = offerRows.length > 0;
  const lock = onLock && row('lock', t('lock-now'), undefined, onLock);
  return <>
    <section className="phone-section" aria-label={t('layout-more')}>
      <ul className="phone-list" data-phone-more>
        {row('diff', t('ide-tab-changes'), files > 0 ? t('changes-files', { count: files }) : undefined, PHONE_DETAILS.changes)}
        {row('copy', t('clipboard-tab'), undefined, PHONE_DETAILS.clipboard)}
        {row('gauge', t('ide-tab-usage'), plan, PHONE_DETAILS.usage)}
        {row('map', t('shell-place-office'), undefined, PHONE_OFFICE)}
        {row('settings', t('device-link'), undefined, '#/device')}
        {onStart && row('plus', t('phone-start'), undefined, onStart)}
        {onPreview && row('monitor', t('preview-panel'), previewUnseen ? t('preview-suggestion-new') : undefined, onPreview)}
        {!offered && lock}
      </ul>
    </section>
    {offered && <section className="phone-section" aria-labelledby={offersHead}>
      <h2 id={offersHead} className="phone-section__title">{t('open-url-more-heading')}</h2>
      <ul className="phone-list" data-phone-more-offers>
        {offerRows.map(offerRow)}
        {offersPast > 0 && <li key="offers-rest"><a className="phone-row" href={PHONE_AGENTS} data-more-row data-more-offers-rest>
          <Icon name="agents" className="size-5 flex-none text-muted" />
          <span className="min-w-0 flex-1"><b className="block truncate font-medium text-ink">{t('open-url-more-rest', { count: offersPast })}</b></span>
          <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
        </a></li>}
      </ul>
    </section>}
    {offered && lock && <section className="phone-section" aria-label={t('lock-now')}><ul className="phone-list">{lock}</ul></section>}
  </>;
}
