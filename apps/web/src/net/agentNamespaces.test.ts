import { describe, expect, it } from 'vitest';
import { agentNamespacesOf } from './agentNamespaces';

const PROGRAM = '/usr/libexec/agora-step/agora';
const enable = (p: string) => `sudo ${p} confinement enable-namespaces ${p}`;
const INSTALL = `sudo install -o root -g root -m 0755 /home/dev/.local/bin/agora ${PROGRAM}`;

describe('agentNamespacesOf (t-10724), as agora_protocol::agent_namespaces_kept', () => {
  it('keeps a code and only the two commands beside a code other than on', () => {
    expect(agentNamespacesOf('on', '')).toEqual({ code: 'on' });
    expect(agentNamespacesOf('on', enable(PROGRAM))).toEqual({ code: 'on' });
    expect(agentNamespacesOf('userns_restricted', enable(PROGRAM))).toEqual({ code: 'userns_restricted', fix: enable(PROGRAM) });
    expect(agentNamespacesOf('profile_moved', INSTALL)).toEqual({ code: 'profile_moved', fix: INSTALL });
    expect(agentNamespacesOf('a_newer_code', '')).toEqual({ code: 'a_newer_code' });
    for (const code of ['', undefined, null, 'On', 'userns-restricted', 'on;id', 'a'.repeat(33)]) {
      expect(agentNamespacesOf(code, enable(PROGRAM)), String(code)).toBeUndefined();
    }
    for (const fix of [
      `${enable(PROGRAM)}; rm -rf ~`, `${enable(PROGRAM)}$(id)`, `${enable(PROGRAM)}\nid`, ` ${enable(PROGRAM)}`, `${enable(PROGRAM)} `,
      `sudo ${PROGRAM} confinement enable-namespaces /home/a/agora`, `sudo ${PROGRAM} confinement disable-namespaces ${PROGRAM}`,
      enable('/home/a/x'), enable('~/agora'), enable('/home/a b/agora'), enable('/home/a/../../bin/agora'),
      enable(`/${'a'.repeat(4096)}/agora`), 'sudo rm -rf /', 'sudo install -o root -g root -m 0755 /home/a/agora /usr/bin/sudo',
    ]) expect(agentNamespacesOf('profile_moved', fix), fix).toEqual({ code: 'profile_moved' });
  });
});
