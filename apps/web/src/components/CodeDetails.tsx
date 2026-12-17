import { useState } from 'react';
import { t } from '../i18n';

// Inline in both an activity row and a chat notice. Keep the diagnostic out of the text until it is requested.
export function CodeDetails({ code }: { code: string }) {
  const [open, setOpen] = useState(false);
  if (!code) return null;
  return <>
    <button type="button" className="tap-inline text-accent underline underline-offset-2" aria-expanded={open}
      onClick={() => setOpen(!open)}>{t('ide-details')}</button>
    {open && <> <code dir="ltr" className="select-all wrap-anywhere">{code}</code></>}
  </>;
}
