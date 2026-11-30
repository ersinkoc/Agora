import { Icon } from '../components/Icon';
import { t } from '../i18n';
import type { WalkInput } from './walk';

const pad = [
  { input: 'turn-left', label: 'office-walk-turn-left', direction: 'left' },
  { input: 'forward', label: 'office-walk-forward', direction: 'up' },
  { input: 'turn-right', label: 'office-walk-turn-right', direction: 'right' },
  { input: 'left', label: 'office-walk-left', direction: 'left' },
  { input: 'back', label: 'office-walk-back', direction: 'down' },
  { input: 'right', label: 'office-walk-right', direction: 'right' },
] as const;

export function WalkHud({ label, press, nudge, inspect }: {
  label?: string;
  press: (input: WalkInput, pressed: boolean) => void;
  nudge: (input: WalkInput) => void;
  inspect: () => void;
}) {
  return <div className="office-walk-hud">
    <span className="office-reticle" data-target={!!label} aria-hidden="true" />
    {label && <div className="office-walk-prompt">
      <button type="button" className="kit-btn" onClick={inspect}><kbd aria-hidden="true">E</kbd>{label}</button>
    </div>}
    <div className="office-walk-pad" role="group" aria-label={t('office-walk-pad')}>
      {pad.map(({ input, label, direction }) => (
        <button key={input} type="button" className="kit-btn kit-btn--sm" data-direction={direction} data-turn={input.startsWith('turn-')}
          aria-label={t(label)} title={t(label)}
          onPointerDown={(event) => {
            if (event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
            press(input, true);
          }}
          onPointerUp={() => press(input, false)}
          onPointerCancel={() => press(input, false)}
          onLostPointerCapture={() => press(input, false)}
          onClick={(event) => { if (!event.detail) nudge(input); }}>
          <Icon name={input.startsWith('turn-') ? 'history' : 'chevron'} />
        </button>
      ))}
    </div>
  </div>;
}
