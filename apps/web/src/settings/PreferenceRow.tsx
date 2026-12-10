import * as Dialog from '@radix-ui/react-dialog';
import { useRef, useState, type ReactNode } from 'react';
import { Button, SettingRow } from '../components/kit';
import { t } from '../i18n';
import type { SettingReset } from './register';

interface RowProps {
  setting: SettingReset;
  hint?: ReactNode;
  children: (labelId: string, hintId: string | undefined) => ReactNode;
}

export function PreferenceRow({ setting, hint, children }: RowProps) {
  return (
    <SettingRow label={<span data-setting-row={setting.id}>{t(setting.labelKey)}{setting.changed && <span className="settings-changed-dot" aria-hidden />}</span>}
      hint={hint ?? (setting.descKey ? t(setting.descKey) : undefined)}>
      {(labelId, hintId) => <>
        {children(labelId, hintId)}
        {setting.canReset && (
          <Button variant="ghost" size="sm" className="settings-row-reset"
            aria-label={t('settings-reset-row-label', { name: t(setting.labelKey), value: setting.defaultName() })}
            onClick={(event) => {
              const controls = event.currentTarget.parentElement;
              setting.reset();
              requestAnimationFrame(() => controls?.querySelector<HTMLElement>('select, input, [role="switch"], [role="radio"][tabindex="0"]')?.focus());
            }}>
            {t('settings-reset-row', { value: setting.defaultName() })}
          </Button>
        )}
      </>}
    </SettingRow>
  );
}

export function ResetSection({ settings }: { settings: readonly SettingReset[] }) {
  const [preview, setPreview] = useState<string[]>();
  const changed = settings.filter((setting) => setting.canReset);
  const confirmed = changed.filter((setting) => preview?.includes(setting.id));
  const trigger = useRef<HTMLButtonElement>(null);
  const fallback = useRef<HTMLElement | null>(null);
  return (
    <Dialog.Root open={preview !== undefined} onOpenChange={(open) => setPreview(open ? changed.map((setting) => setting.id) : undefined)}>
      {changed.length > 0 && (
        <Dialog.Trigger ref={trigger} className="kit-btn" data-variant="secondary" onClick={(event) => {
          fallback.current = event.currentTarget.closest('.set-card')
            ?.querySelector<HTMLElement>('.kit-setting__control :is(select, input, button):not(:disabled)') ?? null;
        }}>{t('settings-reset-section')}</Dialog.Trigger>
      )}
      <Dialog.Portal>
        <Dialog.Overlay className="kit-overlay" />
        <Dialog.Content className="kit-dialog settings-reset-dialog" onCloseAutoFocus={(event) => {
          event.preventDefault();
          (trigger.current ?? fallback.current)?.focus();
        }}>
          <Dialog.Title className="kit-dialog__title">{t('settings-reset-title')}</Dialog.Title>
          <Dialog.Description className="kit-dialog__body">{t('settings-reset-body')}</Dialog.Description>
          <ul className="settings-reset-list">
            {confirmed.map((setting) => <li key={setting.id}>{t('settings-reset-item', { name: t(setting.labelKey), value: setting.defaultName() })}</li>)}
          </ul>
          {confirmed.some((setting) => setting.usesHub) && <p className="kit-dialog__body">{t('settings-reset-theme-sync')}</p>}
          <div className="kit-dialog__actions">
            <Dialog.Close asChild><Button>{t('settings-reset-cancel')}</Button></Dialog.Close>
            <Button variant="primary" disabled={!confirmed.length} onClick={() => {
              for (const setting of confirmed) setting.reset();
              setPreview(undefined);
            }}>{t('settings-reset-confirm')}</Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
