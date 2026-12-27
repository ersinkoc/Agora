import { visible } from '../net/hidden';

const clusters = typeof Intl.Segmenter === 'function' ? new Intl.Segmenter() : undefined;

// Flex items introduce spaces in an accessible name and line breaks on copy. Keep one
// real text node. The two decorative parts leave the distinguishing end visible.
export function MiddleEllipsis({ name, title }: { name: string; title?: string }) {
  const text = visible(name);
  const tip = title ?? text;
  if (text.length <= 10) return <bdi className="middle-ellipsis" title={tip}>{text}</bdi>;
  const end = text.match(/ · \d+$/u)?.[0] ?? text.match(/\s\S{1,8}$/u)?.[0] ?? (clusters ? Array.from(clusters.segment(text), (part) => part.segment).slice(-8).join('')
    : Array.from(text).slice(-8).join(''));
  return <bdi className="middle-ellipsis" title={tip}>
    <span aria-hidden="true" data-text={text.slice(0, -end.length)} />
    <span className="sr-only">{text}</span>
    <span aria-hidden="true" data-text={end} />
  </bdi>;
}
