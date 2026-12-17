import type { InputHTMLAttributes, Ref } from 'react';
import { Icon } from '../Icon';

// The one filter field (ADR-0024 Amendment B, S4): a search icon inside the field, then the text, 32 px high (the touch height on a
// coarse pointer), on the inset surface with the inputs' line; the whole field takes the focus ring. Every list and page filters with
// it. `label` names it for a screen reader and is its placeholder unless `placeholder` says a shorter word; `className` adds the place's
// own layout (margin, width) to the field, never its look.
export function FilterField({ value, onChange, label, placeholder, className, inputRef, ...rest }: {
  value: string; onChange: (value: string) => void; label: string; placeholder?: string; className?: string; inputRef?: Ref<HTMLInputElement>;
} & Omit<InputHTMLAttributes<HTMLInputElement>, 'value' | 'onChange' | 'type' | 'className' | 'placeholder'>) {
  return (
    <label className={`kit-filter${className ? ` ${className}` : ''}`}>
      <Icon name="search" className="kit-filter__icon" />
      <input ref={inputRef} type="search" value={value} aria-label={label} placeholder={placeholder ?? label} {...rest} onChange={(e) => onChange(e.target.value)} />
    </label>
  );
}
