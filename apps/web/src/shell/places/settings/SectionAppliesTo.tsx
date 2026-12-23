// t-13635 (row 4 of the settings table): the "Applies to" line above a Settings section, the same on the shell and the phone.
import { t } from '../../../i18n';
import { AppliesTo } from '../../../components/kit';
import { sectionScope, type SettingsSection } from './sections';

/** A section's own scope, true for every control in it, and where one of them keeps its choice elsewhere, that too. */
export function SectionAppliesTo({ section }: { section: SettingsSection }) {
  const { scopeKey, widerKey } = sectionScope(section);
  return <AppliesTo scope={t(scopeKey)} wider={widerKey ? t(widerKey) : undefined} />;
}
