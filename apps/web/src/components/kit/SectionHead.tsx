import type { CSSProperties, ReactElement } from 'react';
import { Icon, type IconName } from '../Icon';
import type { ButtonProps } from './Button';

// A subject, never a state. The adjacent title supplies the name.
export function Tile({ icon, colour }: { icon: IconName; colour: 'violet' | 'teal' | 'sky' | 'slate' }) {
  return <span aria-hidden="true" className="kit-tile" style={{ '--tile': `var(--agent-${colour})` } as CSSProperties}>
    <Icon name={icon} className="size-3.5" />
  </span>;
}

type Action = ReactElement<ButtonProps>;
type Props = {
  title: string;
  hint?: string;
  tile?: ReactElement;
  level?: 2 | 3 | 4;
  actions?: Action | readonly [Action, Action];
};

export function SectionHead({ title, hint, tile, level = 2, actions }: Props) {
  const Heading = `h${level}` as const;
  return <div className="kit-section-head">
    {tile}
    <div className="min-w-0 grow basis-36">
      <Heading className="m-0 truncate" title={title}>{title}</Heading>
      {hint && <p className="m-0 truncate text-caption text-muted" title={hint}>{hint}</p>}
    </div>
    {actions && <div className="flex flex-wrap gap-2">{actions}</div>}
  </div>;
}
