// The window's own notes in the status line: an agent that could not be removed, a typing grant that covers a whole project or machine, the
// public link, the plugins' items, safe mode.
import type { ComponentProps } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { TypingGrantsStatus } from '../terminal/TypingGrantChip';
import { PublicReach } from '../components/SignedIn';
import { forgetWords } from '../net/forget';
import type { Refusal } from '../net/errorText';
import { SafeModeNote } from '../plugins/PluginsDialog';
import { SAFE } from '../plugins/safe';
import { PluginPresentation } from '../plugins/PluginPresentation';

export function ShellNotes({ forgetError, machines, fleet, plugins, panes, openPane, narrow }: {
  forgetError?: string | Refusal;
  machines: readonly MachineModel[];
  fleet: readonly AgentTileModel[];
  plugins: ComponentProps<typeof PluginPresentation>['plugins'];
  panes: ComponentProps<typeof PluginPresentation>['panes'];
  openPane: (id: string) => void;
  narrow: boolean;
}) {
  return <>
    {forgetError && <span role="alert" className="truncate text-danger">{forgetWords(forgetError)}</span>}
    {/* t-4403: a typing grant for a whole project or machine, once here rather than in every pane it covers. */}
    <TypingGrantsStatus machines={machines} projects={fleet} />
    <PublicReach variant="bar" />
    <PluginPresentation plugins={plugins} panes={panes} openPane={openPane} narrow={narrow} />
    {SAFE && <span className="flex-1" />}
    {SAFE && <SafeModeNote bar />}
  </>;
}
