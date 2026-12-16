// Settings → Advanced → Settings file (t-5516 step 8): this browser's choices saved to a file, and a file applied here (settings/transfer.ts
// has the rules). The file is chosen by the person; one over the cap is refused before it is read. What it came to is said in a status line.
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { Button, SettingRow } from '../components/kit';
import { Icon } from '../components/Icon';
import { SETTINGS } from './register';
import { exportSettings, importSettings, SETTINGS_FILE_MAX, type ImportResult } from './transfer';

function download(text: string) {
  try {
    const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = 'agora-settings.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  } catch { /* nothing to save to here */ }
}

const labelOf = (id: string) => { const row = Object.values(SETTINGS).find((r) => r.id === id); return row ? t(row.labelKey) : id; };

export function resultText(r: ImportResult): string {
  if (r.bad) return t('settings-file-bad');
  const parts = [t('settings-file-applied', { count: r.applied })];
  if (r.notNow.length > 0) parts.push(t('settings-file-not-now', { names: r.notNow.map(labelOf).join(', ') }));
  if (r.skipped > 0) parts.push(t('settings-file-skipped', { count: r.skipped }));
  return parts.join(' ');
}

export function SettingsFile() {
  const input = useRef<HTMLInputElement>(null);
  const readGen = useRef(0);
  const [said, setSaid] = useState<{ text: string; bad: boolean } | undefined>();
  useEffect(() => () => { readGen.current += 1; }, []);
  const read = (file: File | undefined) => {
    if (!file) return;
    const gen = ++readGen.current;
    if (file.size > SETTINGS_FILE_MAX) { setSaid({ text: t('settings-file-bad'), bad: true }); return; }
    void file.text().then(
      (text) => {
        if (readGen.current !== gen) return;
        const r = importSettings(text);
        setSaid({ text: resultText(r), bad: r.bad });
      },
      () => {
        if (readGen.current === gen) setSaid({ text: t('settings-file-bad'), bad: true });
      },
    );
  };
  return (
    <SettingRow label={t('settings-file')} hint={
      <>
        {t('settings-file-hint')}
        {said && <span role="status" data-settings-file-said className={`block ${said.bad ? 'text-danger' : 'text-ink'}`}>{said.text}</span>}
      </>
    }>
      {() => (
        <span className="flex flex-wrap gap-2" data-settings-file>
          <Button size="sm" onClick={() => { download(exportSettings()); setSaid(undefined); }}><Icon name="download" className="size-3.5" />{t('settings-file-export')}</Button>
          <Button size="sm" onClick={() => input.current?.click()}><Icon name="upload" className="size-3.5" />{t('settings-file-import')}</Button>
          <input ref={input} type="file" accept=".json,application/json" hidden aria-hidden tabIndex={-1}
            onChange={(e) => { read(e.target.files?.[0]); e.target.value = ''; }} />
        </span>
      )}
    </SettingRow>
  );
}
