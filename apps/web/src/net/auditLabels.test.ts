import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { t } from '../i18n';
import { actionKey } from './audit';

// t-935: the Activity page names each command the hub audits by its variant of `CommandRequest.command` (the field's name in CamelCase,
// as prost names it: `enroll` is "Enroll"). One with
// no words in web.ftl was shown raw ("PreviewList", "hub.record_publish"); every command now has a label, and a new one must too.
it('has words for every command the audit trail can name', () => {
  const proto = readFileSync('../../schema/agora/v1/commands.proto', 'utf8');
  const body = proto.slice(proto.indexOf('oneof command {'));
  const camel = (field: string) => field.split('_').map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join('');
  const names = [...body.slice(0, body.indexOf('\n  }')).matchAll(/^\s+[A-Z][A-Za-z0-9]+ ([a-z_0-9]+) = \d+;/gm)].map((m) => camel(m[1] as string));
  expect(names.length).toBeGreaterThan(100);
  const missing = names.filter((n) => t(actionKey(n)) === actionKey(n));
  expect(missing).toEqual([]);
  for (const a of ['hub.record_draft', 'hub.record_publish', 'hub.record_offer', 'theme_catalog.on', 'metrics_token.create', 'node.forget']) {
    expect(t(actionKey(a)), a).not.toBe(actionKey(a));
  }
});
