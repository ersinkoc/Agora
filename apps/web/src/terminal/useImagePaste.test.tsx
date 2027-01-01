// @vitest-environment jsdom
// ADR-0199 (t-11708): an image pasted or dropped on an agent's pane goes to its machine, and its path there is typed through the pane's paste,
// with the note line saying what happened.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { TerminalRenderer } from './renderer';
import type { PaneImages, PaneImagesOff } from './paneImages';
import { useImagePaste } from './useImagePaste';

const upload = vi.hoisted(() => ({ prepare: vi.fn(), send: vi.fn() }));
vi.mock('../net/attachImage', async (actual) => ({
  ...(await actual<typeof import('../net/attachImage')>()),
  prepareImage: upload.prepare,
  uploadImage: upload.send,
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
let take: (files: File[], refused?: string[]) => void = () => {};
let note: string | undefined;
const pane = { paste: vi.fn(), focus: vi.fn() };
const renderer = { current: pane as unknown as TerminalRenderer };

function Probe({ images }: { images: PaneImages | PaneImagesOff | undefined }) {
  const r = useImagePaste(images, renderer);
  take = r.take as typeof take;
  note = r.note;
  return null;
}

// As TerminalView does: a new, equal PaneImages object on every render (the window's lookup builds one per call).
let agentId = 'agent-7';
function Fresh() {
  const r = useImagePaste(target({ agentId }), renderer);
  take = r.take as typeof take;
  note = r.note;
  return null;
}

let granted: (() => void) | undefined;
const target = (over: Partial<PaneImages> = {}): PaneImages => ({
  node: 'n1', agentId: 'agent-7', send: vi.fn(), machine: 'laptop', windows: false, prefix: '',
  onGranted: (l) => { granted = l; return () => { granted = undefined; }; }, ...over,
});
const file = (name = 'shot.png') => new File([new Uint8Array([1])], name);
const settle = async () => { await vi.dynamicImportSettled(); for (let i = 0; i < 4; i++) await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  upload.prepare.mockReset().mockResolvedValue({ bytes: new Uint8Array([1]), type: 'image/png' });
  upload.send.mockReset();
  pane.paste.mockReset();
  granted = undefined;
  agentId = 'agent-7';
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

describe('an image on an agent pane', () => {
  it('types the quoted path on the agent machine and says where it went', async () => {
    upload.send.mockResolvedValue({ path: '/home/p/.agora/attachments/agent-7/x 1.png' });
    act(() => root.render(<Probe images={target()} />));
    act(() => take([file()]));
    await settle();
    expect(pane.paste).toHaveBeenCalledWith('"/home/p/.agora/attachments/agent-7/x 1.png" ');
    expect(note).toBe('Image sent to laptop');
  });

  it('sends at most six, and says the limit', async () => {
    upload.send.mockResolvedValue({ path: '/a.png' });
    act(() => root.render(<Probe images={target()} />));
    act(() => take(Array.from({ length: 8 }, (_, i) => file(`${i}.png`))));
    await settle();
    expect(pane.paste).toHaveBeenCalledTimes(6);
    expect(note).toBe('Up to 6 images per message.');
  });

  it("says the node's refusal in words, and types nothing", async () => {
    upload.send.mockResolvedValue({ refused: 'too-large' });
    act(() => root.render(<Probe images={target()} />));
    act(() => take([file()]));
    await settle();
    expect(pane.paste).not.toHaveBeenCalled();
    expect(note).toBe('This image is too big to send (up to 8 MB).');
    upload.prepare.mockResolvedValue({ refused: 'type' });
    act(() => take([file('a.svg')]));
    await settle();
    expect(note).toBe('Only PNG, JPEG, GIF and WebP images can be sent.');
  });

  it("waits for the owner's typing OK, then sends the image once more", async () => {
    upload.send.mockResolvedValueOnce({ grant: true }).mockResolvedValueOnce({ path: '/a.png' });
    act(() => root.render(<Probe images={target()} />));
    act(() => take([file()]));
    await settle();
    expect(note).toBe('Allow typing into this agent, and the image goes. After two minutes, paste it again.');
    expect(pane.paste).not.toHaveBeenCalled();
    act(() => granted?.());
    await settle();
    expect(upload.send).toHaveBeenCalledTimes(2);
    expect(pane.paste).toHaveBeenCalledWith('/a.png ');
  });

  it("says once why a pane takes no image, and does nothing for a pane that is no agent's", async () => {
    act(() => root.render(<Probe images="machine" />));
    act(() => take([file()]));
    expect(note).toBe("This agent's machine can't take images yet.");
    act(() => root.render(<Probe images="kind" />));
    act(() => take([file()]));
    expect(note).toBe('This agent takes no images.');
    act(() => root.render(<Probe images={undefined} />));
    act(() => take([file()]));
    await settle();
    expect(upload.prepare).not.toHaveBeenCalled();
  });

  it("says a file the desktop shell would not hand over, after the others went", async () => {
    upload.send.mockResolvedValue({ path: '/a.png' });
    act(() => root.render(<Probe images={target({ windows: true })} />));
    act(() => take([file()], ['type']));
    await settle();
    expect(pane.paste).toHaveBeenCalledWith('/a.png ');
    expect(note).toBe('Only PNG, JPEG, GIF and WebP images can be sent.');
  });

  it('sends every image of a drop though the pane renders a new, equal target between them (agent-249 M1)', async () => {
    // The first upload stays open while the pane renders again (its note changed), as in the window.
    let first: (v: unknown) => void = () => {};
    upload.send.mockReturnValueOnce(new Promise((r) => { first = r; })).mockResolvedValueOnce({ path: '/b.png' });
    act(() => root.render(<Fresh />));
    act(() => take([file('a.png'), file('b.png')]));
    await settle();
    act(() => root.render(<Fresh />));
    first({ path: '/a.png' });
    await settle();
    expect(pane.paste.mock.calls).toEqual([['/a.png '], ['/b.png ']]);
    expect(note).not.toBe('Sending the image…');
  });

  it('sends a held image once the OK is given, though the pane rendered again meanwhile (agent-249 M1)', async () => {
    upload.send.mockResolvedValueOnce({ grant: true }).mockResolvedValueOnce({ path: '/a.png' });
    act(() => root.render(<Fresh />));
    act(() => take([file()]));
    await settle();
    act(() => root.render(<Fresh />));
    act(() => granted?.());
    await settle();
    expect(pane.paste).toHaveBeenCalledOnce();
    expect(pane.paste).toHaveBeenCalledWith('/a.png ');
  });

  it('keeps waiting when a change of grants gives none, within the same bound (agent-249 N1)', async () => {
    upload.send.mockResolvedValueOnce({ grant: true }).mockResolvedValueOnce({ grant: true }).mockResolvedValueOnce({ path: '/a.png' });
    act(() => root.render(<Fresh />));
    act(() => take([file()]));
    await settle();
    act(() => granted?.());
    await settle();
    expect(note).toBe('Allow typing into this agent, and the image goes. After two minutes, paste it again.');
    expect(pane.paste).not.toHaveBeenCalled();
    act(() => granted?.());
    await settle();
    expect(upload.send).toHaveBeenCalledTimes(3);
    expect(pane.paste).toHaveBeenCalledWith('/a.png ');
  });

  it("stops, and clears its note, when the pane shows another agent before the image went", async () => {
    upload.send.mockResolvedValueOnce({ grant: true });
    act(() => root.render(<Fresh />));
    act(() => take([file()]));
    await settle();
    agentId = 'agent-8';
    act(() => root.render(<Fresh />));
    act(() => granted?.());
    await settle();
    expect(upload.send).toHaveBeenCalledOnce();
    expect(pane.paste).not.toHaveBeenCalled();
    expect(note).toBeUndefined();
  });
});
