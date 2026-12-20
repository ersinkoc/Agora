// t-11050 (ADR-0024 Amendment C, S1): the addresses of the window's places, old and new, and where each lands. Older desktop apps,
// notifications, bookmarks and links in messages carry the old ones, so every one keeps landing. The new ones (English ids, never
// translated) are the ones the shell writes (S2, `addressOfPlace`): an old one is replaced by its new form, and every move to a place or an
// item writes its address, so Back, a reload and a copied link come back to it. S3 to S6 move places into others (Needs you into Home, Changes into
// Projects, Usage and Office into Machines); only this table changes then, never an address. Pure, so the table and its tests are one list.
import { ALL_BOARDS, type PlaceId } from '../shell/place';
import { machineAddressParts } from '../shell/machineItem';
import { boardPageOf, projectPageSegment } from '../shell/projectPage';
import { HOME_NEEDS_ALL, HOME_OVERVIEW, homeNeedsItem, homeReviewItem, parseHomeItem } from './homeItem';

export interface PlaceTarget { place: PlaceId; item?: string; section?: string }

const decode = (s: string | undefined): string | undefined => { if (!s) return undefined; try { return decodeURIComponent(s) || undefined; } catch { return undefined; } };
const target = (place: PlaceId, item?: string, section?: string): PlaceTarget => ({ place, ...(item === undefined ? {} : { item }), ...(section === undefined ? {} : { section }) });

/** S5 (t-11053): the panes that left Tools for a place of their own, and the place a saved pane of each (browser storage) now points to.
 *  The window never offers them; S3, S4 and S5c each change a line here as their place moves (Map and Usage into Machines, Projects,
 *  Needs you into Home). */
export const MOVED_PANES: Readonly<Record<string, PlaceId>> = Object.freeze({
  fleet: 'home', approvals: 'home', tasks: 'board', messages: 'chat', usage: 'usage', map: 'office',
});
/** The place a pane of `panel` now points to; none for a panel that is still offered. */
export const movedPane = (panel: string): PlaceId | undefined => (Object.hasOwn(MOVED_PANES, panel) ? MOVED_PANES[panel] : undefined);

/** The new address of each old one, once its place has moved (S3 to S5); until then the shell writes `addressOfPlace`'s (the old ones keep landing). */
export const NEW_ADDRESS: Readonly<Record<string, string>> = {
  '#/needs': '#/home', '#/approvals': '#/home/needs', '#/board': '#/projects', '#/changes': '#/projects', '#/messages': '#/chat',
  '#/agent': '#/agents', '#/device': '#/settings', '#/usage': '#/machines', '#/office': '#/machines',
};

/** The place an address names (old or new), with the item and section chosen in it; none for an address that is not a place's: the window,
 *  `#/demo`, and the pages that have their own handling (an agent). */
export function placeOfAddress(hash: string): PlaceTarget | undefined {
  const [head = '', ...rest] = hash.replace(/^#\//, '').split('/');
  const [first, second] = rest;
  switch (head) {
    // Old.
    case 'device':
    // Section and row ids cannot contain slashes. An encoded slash must not select another row.
    case 'settings': return target('settings', rest.some((s) => /%2f/i.test(s)) ? undefined : itemOfSegments(rest));
    case 'catalog': return target('settings', first === 'plugins' ? 'plugins/catalog' : 'appearance/catalog');
    case 'theme': return target('settings', 'appearance');
    case 'audit': return target('settings', 'audit');
    // t-11053 (S5c): Needs you is Home's queue; a request's old address opens it there.
    case 'needs': return target('home');
    case 'approvals': return homeItem(decode(first), homeNeedsItem);
    case 'board': return target('board');
    case 'changes': return target('board', ALL_BOARDS, 'changes');
    case 'usage': return target('usage');
    case 'office': return target('office');
    case 'messages': return target('chat', decode(first));
    // New: #/home[/needs[/<approval or join>]|/review/<task>|/overview], #/agents[/<agent>], #/projects[/<project>[/<tab>]], #/chat[/<room>].
    // #/home/needs alone is every request as a card (t-11691).
    case 'home': return first === 'needs' ? (second ? homeItem(decode(second), homeNeedsItem) : target('home', HOME_NEEDS_ALL))
      : first === 'review' ? homeItem(decode(second), homeReviewItem)
      : first === HOME_OVERVIEW ? target('home', HOME_OVERVIEW) : target('home');
    case 'agents': return target('agents', decode(first));
    case 'projects': {
      const item = decode(first);
      return target('board', item, item ? boardPageOf(decode(second)) : undefined);
    }
    case 'chat': return target('chat', decode(first));
    // S3: #/machines[/<machine>[/<part>] | /plans | /map]: the whole rest is the place's item (shell/machineItem.ts).
    case 'machines': return target('machines', itemOfSegments(rest));
    default: return undefined;
  }
}

// Section/row and other multi-part paths keep the slashes between their parts.
const withSegments = (base: string, parts: readonly string[]): string =>
  parts.length ? `${base}/${parts.map(encodeURIComponent).join('/')}` : base;

function itemOfSegments(rest: readonly string[]): string | undefined {
  const parts: string[] = [];
  for (const raw of rest) {
    const part = decode(raw);
    if (!part) return undefined;
    parts.push(part);
  }
  return parts.join('/') || undefined;
}

/** Home with one of its items, or Home alone when the address names none. */
const homeItem = (key: string | undefined, item: (key: string) => string): PlaceTarget => (key ? target('home', item(key)) : target('home'));

const withItem = (base: string, item: string | undefined): string => (item ? `${base}/${encodeURIComponent(item)}` : base);

// Every written address round-trips through placeOfAddress. Machines (S3) writes `#/machines[/<machine>[/<part>]]`, its id one encoded
// part, and `#/machines/plans` or `/map` for All machines' tabs; on a phone or with the shell off the same address opens the Machines page.
export function addressOfPlace(place: PlaceId, item?: string, section?: string): string {
  switch (place) {
    case 'settings': return withSegments('#/settings', item ? item.split('/') : []);
    case 'home': {
      const at = parseHomeItem(item);
      return at?.kind === 'needs' ? withItem('#/home/needs', at.key) : at?.kind === 'needs-all' ? '#/home/needs'
        : at?.kind === 'review' ? withItem('#/home/review', at.id) : at ? `#/home/${HOME_OVERVIEW}` : '#/home';
    }
    case 'agents': return withItem('#/agents', item);
    case 'board': {
      const page = projectPageSegment(section);
      return item && page ? withSegments('#/projects', [item, page]) : withItem('#/projects', item);
    }
    case 'chat': return withItem('#/chat', item);
    case 'usage': return '#/usage';
    case 'office': return '#/office';
    case 'machines': return withSegments('#/machines', machineAddressParts(item));
    default: return '#/';
  }
}
