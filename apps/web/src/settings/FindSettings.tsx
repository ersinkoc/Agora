import { useEffect, useId, useRef, useState, type ReactNode, type RefObject } from 'react';
import { FilterField, ListRow } from '../components/kit';
import { t } from '../i18n';
import { findSettings, type SettingsSearchEntry } from './search';

export const SETTINGS_FIND_INPUT = 'input[data-settings-find]';

/** `focus` answers false when its field is not on screen, and leaves the key to whoever can show it. */
export function useSettingsFindShortcut(enabled: boolean, focus: () => void | false) {
  useEffect(() => {
    if (!enabled) return;
    const find = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.shiftKey || event.altKey || !(event.ctrlKey || event.metaKey)
        || event.key.toLowerCase() !== 'f' || document.querySelector('[role="dialog"]')) return;
      if (focus() !== false) event.preventDefault();
    };
    document.addEventListener('keydown', find, true);
    return () => document.removeEventListener('keydown', find, true);
  }, [enabled, focus]);
}

export function FindSettings({ entries, onChoose, children }: {
  entries: readonly SettingsSearchEntry[];
  onChoose: (entry: SettingsSearchEntry) => void;
  children: ReactNode;
}) {
  const [query, setQuery] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();
  useSettingsFindShortcut(true, () => {
    // Covered by the shell's health view (#1280): the shell uncovers it first.
    if (input.current?.closest('[hidden]')) return false;
    input.current?.focus();
  });
  const searching = query.trim() !== '';
  const matches = findSettings(entries, query);
  const groups = new Map<string, { label: string; entries: SettingsSearchEntry[] }>();
  for (const match of matches) {
    const key = match.place ?? match.section;
    const group = groups.get(key);
    if (group) group.entries.push(match); else groups.set(key, { label: match.sectionLabel, entries: [match] });
  }
  const choose = (entry: SettingsSearchEntry) => { setQuery(''); onChoose(entry); };
  return (
    <>
      <FilterField inputRef={input} data-settings-find value={query} label={t('settings-find')} aria-controls={id} className="settings-find shell-side-filter"
          onChange={setQuery} onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.keyCode === 229) return;
            if (event.key === 'Escape' && searching) {
              event.preventDefault();
              setQuery('');
            } else if (event.key === 'ArrowDown' && matches.length) {
              event.preventDefault();
              list.current?.querySelector('button')?.focus();
            } else if (event.key === 'Enter' && matches[0]) {
              event.preventDefault();
              choose(matches[0]);
            }
          }} />
      <div id={id} ref={list} className={searching ? 'settings-find-results' : 'contents'}>
        {searching ? (matches.length ? [...groups].map(([section, group]) => (
          <section key={section} aria-label={group.label}>
            <h3>{group.label}</h3>
            {group.entries.map((entry) => <ListRow key={entry.row ?? entry.anchor} label={entry.row || entry.place ? entry.label : t('settings-find-open-section', { name: entry.sectionLabel })}
              onClick={() => choose(entry)} />)}
          </section>
        )) : <p role="status">{t('settings-find-empty')}</p>) : children}
      </div>
    </>
  );
}

const marked = new WeakMap<HTMLElement, ReturnType<typeof setTimeout>>();

function settingsRow(root: ParentNode, row: string) {
  return [...root.querySelectorAll<HTMLElement>('[data-setting-row]')].find((item) => item.dataset.settingRow === row)
    ?.closest<HTMLElement>('.kit-setting');
}

function clearMark(target: HTMLElement) {
  clearTimeout(marked.get(target));
  delete target.dataset.settingRevealed;
  marked.delete(target);
}

export function revealSetting(root: ParentNode, row: string): boolean {
  const target = settingsRow(root, row);
  if (!target) return false;
  // A row folded under More (MoreRows) or another closed fold is opened first, so it can be seen and focused.
  for (let fold = target.closest('details'); fold; fold = fold.parentElement?.closest('details') ?? null) fold.open = true;
  clearMark(target);
  target.dataset.settingRevealed = '';
  target.scrollIntoView?.({ block: 'center' });
  target.querySelector<HTMLElement>(':is([tabindex="0"], select, input, button:not([tabindex])):not(:disabled)')?.focus({ preventScroll: true });
  marked.set(target, setTimeout(() => clearMark(target), 1800));
  return true;
}

export function useSettingsReveal(root: RefObject<HTMLElement | null>, row: string | undefined) {
  useEffect(() => {
    const region = root.current;
    if (!region || !row) return;
    let target: HTMLElement | null | undefined;
    let pending: MutationObserver | undefined;
    const reveal = () => {
      if (revealSetting(region, row)) {
        target = settingsRow(region, row);
      } else if (region.querySelector('[data-loading="pane"]')) {
        // A direct link can arrive before the Settings chunk. Watch only until its fallback leaves.
        if (!pending) {
          pending = new MutationObserver(reveal);
          pending.observe(region, { childList: true, subtree: true });
        }
        return;
      } else {
        region.focus({ preventScroll: true });
      }
      pending?.disconnect();
    };
    reveal();
    return () => {
      pending?.disconnect();
      if (target) clearMark(target);
    };
  }, [root, row]);
}
