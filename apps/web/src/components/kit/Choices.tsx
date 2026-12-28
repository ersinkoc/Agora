import type { KeyboardEvent, ReactNode } from 'react';
import { Menu } from '../../layout/Menu';
import { Icon } from '../Icon';

type Option<T> = { value: T; label: string };
type Choice<T, Item> = {
  label: string;
  items: readonly Item[];
  value: T;
  onChange: (value: T) => void;
  disabled?: boolean;
};

// Reuse the window's menu (including its phone sheet and focus return).
export function DropMenu<T extends string>({ label, items, value, onChange, disabled }: Choice<T, Option<T>>) {
  const current = items.find(item => item.value === value)?.label ?? '';
  return <Menu className="kit-btn kit-drop" label={`${label} ${current}`.trim()} disabled={disabled}
    items={items.map(item => ({ label: item.label, checked: item.value === value, run: () => onChange(item.value) }))}>
    <span className="text-muted">{label}</span>
    <span className="truncate">{current}</span>
    <Icon name="chevronDown" className="size-3.5 flex-none" />
  </Menu>;
}

// Pictures are decorative previews. Keep their contents out of the radio's name.
export function PictureChoice<T extends string>({ label, items, value, onChange, disabled }: Choice<T, Option<T> & { picture: ReactNode }>) {
  const at = Math.max(0, items.findIndex(item => item.value === value));
  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    if (disabled) return;
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1, ArrowDown: 1, ArrowUp: -1 }[event.key];
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
      : step === undefined ? -1 : (at + step + items.length) % items.length;
    const item = items[next];
    if (!item) return;
    event.preventDefault();
    onChange(item.value);
    event.currentTarget.querySelectorAll<HTMLButtonElement>('[role=radio]')[next]?.focus();
  };
  return <div className="kit-pictures" role="radiogroup" aria-label={label} aria-disabled={disabled || undefined} onKeyDown={move}>
    {items.map((item, index) => <button key={item.value} type="button" className="kit-picture" role="radio"
      disabled={disabled} aria-checked={index === at} tabIndex={index === at ? 0 : -1} onClick={() => onChange(item.value)}>
      <span className="kit-picture__preview" aria-hidden="true">{item.picture}</span>
      {item.label}
      {index === at && <span className="kit-picture__tick" aria-hidden="true"><Icon name="check" className="size-3.5" /></span>}
    </button>)}
  </div>;
}
