import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ROOT_STEP_INSTALL, ROOT_STEP_PROGRAM, rootStepOf } from './rootStep';

const COMMAND = 'sudo install -o root -g root -m 0755 /home/eda/.local/bin/agora /usr/libexec/agora-step/agora';

describe('the root step left after an update (ADR-0151 Amendment A)', () => {
  it('pins the same install and location as agora-protocol', () => {
    const rs = readFileSync(new URL('../../../../crates/agora-protocol/src/lib.rs', import.meta.url), 'utf8');
    expect(rs).toContain(`pub const ROOT_STEP_PROGRAM: &str = "${ROOT_STEP_PROGRAM}";`);
    expect(rs).toContain(`pub const ROOT_STEP_INSTALL: &str = "${ROOT_STEP_INSTALL}";`);
    expect(rs).toContain('pub const ROOT_STEP_FROM_NAME: &str = "agora";');
  });

  it('keeps the one install of agora over the root copy', () => {
    expect(rootStepOf('0.3.66', COMMAND)).toEqual({ build: '0.3.66', command: COMMAND });
    expect(rootStepOf('0.3.66-rc.1+linux', COMMAND)).toBeDefined();
  });

  // agent-224's review: a person pastes it into a root shell, so nothing else is ever shown.
  it('shows nothing for any other command, path or build', () => {
    const to = ROOT_STEP_PROGRAM;
    for (const command of [
      `${COMMAND}; rm -rf ~`, `${COMMAND} && id`, `${COMMAND}$(id)`, `${COMMAND}\`id\``, `${COMMAND}\nrm -rf ~`, `${COMMAND} `, ` ${COMMAND}`,
      `sudo install -o root -g root -m 0755 /home/a/agora /usr/bin/sudo`,
      `sudo install -o root -g root -m 0755 /home/a/agora /etc/sudoers`,
      `sudo install -o root -g root -m 0755 /home/a/agora /usr/libexec/agora-step/agora2`,
      `sudo install -o root -g root -m 0755 /home/a/agora /usr/libexec/agora-step/../../bin/sudo`,
      `sudo install -o root -g root -m 0755 /home/u/x ${to}`,
      `sudo install -o root -g root -m 0755 /home/u/agora.sh ${to}`,
      `sudo install -o root -g root -m 0755 /home/u/agora/ ${to}`,
      `sudo install -o root -g root -m 0755 ~/agora ${to}`,
      `sudo install -o root -g root -m 0755 agora ${to}`,
      `sudo install -o root -g root -m 0755 /home/a/../agora ${to}`,
      `sudo install -o root -g root -m 0755 /home//agora ${to}`,
      `sudo install -o root -g root -m 0755 /home/a b/agora ${to}`,
      `sudo install -o root -g root -m 0755 /home/ä/agora ${to}`,
      `sudo install -o root -g root -m 4755 /home/a/agora ${to}`,
      `sudo cp /home/a/agora ${to}`,
      `sudo install -o root -g root -m 0755 /${'a'.repeat(4096)}/agora ${to}`,
      '',
    ]) expect(rootStepOf('0.3.66', command), command).toBeUndefined();
    for (const build of ['', '0.3.66; id', '0.3.66\u001b[2J', '0.3.66 ', 'v/0.3', '9'.repeat(65)]) {
      expect(rootStepOf(build, COMMAND), build).toBeUndefined();
    }
    expect(rootStepOf(undefined, undefined)).toBeUndefined();
  });
});
