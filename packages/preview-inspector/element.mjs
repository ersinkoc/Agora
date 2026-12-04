import { MAX_COORDINATE, MAX_PATH_BYTES, MAX_ROLE_BYTES, MAX_SELECTOR_BYTES, MAX_TEXT_BYTES, validTag } from './protocol.mjs';

const HTML = 'http://www.w3.org/1999/xhtml';
const FORBIDDEN = new Set(['script', 'style', 'form', 'input', 'textarea', 'select', 'option', 'optgroup', 'datalist',
  'output', 'iframe', 'frame', 'object', 'embed', 'template', 'noscript']);
const DOM_STEPS = 512;
const ANCESTORS = 64;
const TEXT_DEPTH = 16;
const encoder = new TextEncoder();

function budget() {
  let remaining = DOM_STEPS;
  return () => remaining-- > 0;
}

function visibleElement(el) {
  if (el.namespaceURI !== HTML || FORBIDDEN.has(el.localName)
    || (el.localName === 'button' && el.form) || el.isContentEditable
    || el.hasAttribute('hidden') || el.hasAttribute('inert')
    || el.getAttribute('aria-hidden')?.slice(0, 5).toLowerCase() === 'true'
    || el.hasAttribute('contenteditable') && el.getAttribute('contenteditable')?.slice(0, 6).toLowerCase() !== 'false') {
    return false;
  }
  const style = getComputedStyle(el);
  return style.display !== 'none' && style.visibility !== 'hidden' && style.visibility !== 'collapse'
    && style.contentVisibility !== 'hidden' && style.opacity !== '0';
}

const collapsed = (el) => el.localName === 'details' && !el.open;

// Only the first direct summary is rendered when details is closed. Undefined means the walk ran out of budget.
function detailsSummary(details, step) {
  for (let child = details.firstElementChild; child; child = child.nextElementSibling) {
    if (!step()) return undefined;
    if (child.namespaceURI === HTML && child.localName === 'summary') return child;
  }
  return null;
}

function ancestry(target, step) {
  if (!(target instanceof Element) || target.ownerDocument !== document || !target.isConnected) return null;
  const chain = [];
  for (let el = target; el; el = el.parentElement) {
    if (chain.length === ANCESTORS || !step() || !visibleElement(el)) return null;
    if (chain.length && collapsed(el) && detailsSummary(el, step) !== chain.at(-1)) return null;
    chain.push(el);
    if (el === document.documentElement) return chain;
  }
  // An element in a shadow tree cannot establish visibility up to the document root.
  return null;
}

function tagName(element) {
  return validTag(element.localName) ? element.localName : null;
}

function selectorFor(chain, step) {
  const segments = [];
  let length = 0;
  for (const el of chain) {
    const tag = tagName(el);
    if (!tag) return null;
    let position = 1;
    for (let sibling = el.previousElementSibling; sibling; sibling = sibling.previousElementSibling) {
      if (!step()) return null;
      if (sibling.localName === tag && sibling.namespaceURI === HTML) position++;
    }
    const segment = el === document.documentElement ? tag : `${tag}:nth-of-type(${position})`;
    length += segment.length + (segments.length ? 3 : 0);
    if (length > MAX_SELECTOR_BYTES) return null;
    segments.push(segment);
  }
  return segments.reverse().join(' > ');
}

/** Take a UTF-8 bounded prefix without splitting a code point or encoding an unbounded page string. */
function prefix(source, bytes) {
  let text = '';
  let used = 0;
  for (const point of source.slice(0, bytes + 1)) {
    const size = encoder.encode(point).length;
    if (used + size > bytes) break;
    text += point;
    used += size;
  }
  return { text, used, truncated: text.length < source.length };
}

function textFor(target, step) {
  let text = '';
  let remaining = MAX_TEXT_BYTES;
  let truncated = false;

  function visit(parent, depth) {
    if (depth === TEXT_DEPTH) {
      truncated ||= parent.firstChild !== null;
      return;
    }
    if (collapsed(parent)) {
      const summary = detailsSummary(parent, step);
      if (summary === undefined) truncated = true;
      else if (summary && visibleElement(summary)) visit(summary, depth + 1);
      return;
    }
    for (let child = parent.firstChild; child; child = child.nextSibling) {
      if (!step()) {
        truncated = true;
        return;
      }
      if (child.nodeType === Node.ELEMENT_NODE && visibleElement(child)) {
        // A shadow host can itself be described, without taking text from its shadow tree.
        visit(child, depth + 1);
      } else if (child.nodeType === Node.TEXT_NODE) {
        const part = prefix(child.substringData(0, remaining + 1), remaining);
        text += part.text;
        remaining -= part.used;
        if (part.text.length < child.length) {
          truncated = true;
          return;
        }
      }
      if (!remaining) {
        truncated ||= child.nextSibling !== null;
        return;
      }
    }
  }

  visit(target, 0);
  return { text: text.trim() || null, textTruncated: truncated };
}

function rectangle(target) {
  const { x, y, width, height } = target.getBoundingClientRect();
  if (![x, y, width, height].every((n) => Number.isFinite(n) && Math.abs(n) <= MAX_COORDINATE)
    || width <= 0 || height <= 0) return null;
  return { x, y, width, height };
}

export function previewOutline(target) {
  return ancestry(target, budget()) && rectangle(target);
}

export function describePreviewElement(target) {
  const step = budget();
  const chain = ancestry(target, step);
  if (!chain) return null;
  const tag = tagName(target);
  const rect = rectangle(target);
  if (!tag || !rect) return null;
  const role = target.getAttribute('role');
  const label = textFor(target, step);
  const path = prefix(location.pathname, MAX_PATH_BYTES);
  return {
    tag, role: role && role.length <= MAX_ROLE_BYTES && encoder.encode(role).length <= MAX_ROLE_BYTES ? role : null,
    selector: selectorFor(chain, step), ...label, path: path.text, pathTruncated: path.truncated, rect,
  };
}
