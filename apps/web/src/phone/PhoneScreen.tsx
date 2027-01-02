// What the phone's screens share: the frame around one, what each is given, a machine's name, and what an agent is doing.
import { useScrollFocus } from '../components/useScrollFocus';
import { InitialConnection } from '../net/agentLife';
import { PublicReach } from '../components/SignedIn';
import { useMovesCards } from '../components/useAnswerGuard';
import { useContext, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, MachineModel } from '../net/view';
import { WindowHeader } from '../shell/WindowButtons';
import { PhoneNoticeSpace } from '../components/phoneNoticeContext';
import { foldProjectId } from '../terminal/typingGrant';
import type { StartChoice } from '../components/StartApproval';
import { InPhonePlaces, PhoneLinkRow, topDrag, useVisibleHeight } from './PhoneFrame';
import type { BoardModel } from '../net/view';
import { SafeModeNote } from '../plugins/PluginsDialog';
import { SAFE } from '../plugins/safe';
import { useRootMark } from '../design/rootMark';
import { agentDoing } from '../office/model';
import { activityText } from '../net/activityText';

export type Resolve = (approval: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => unknown;

export function PhoneShell({ focusScroll = false, top, bottom, dock, children, label, waitForView, navigation }: { focusScroll?: boolean; waitForView?: boolean; top: ReactNode; bottom?: ReactNode; dock?: ReactNode; children: ReactNode; label: string; navigation?: ReactNode }) {
  const focus = useScrollFocus<HTMLElement>(focusScroll);
  const initial = useContext(InitialConnection);
  const inPlaces = useContext(InPhonePlaces);
  const { height, top: offset } = useVisibleHeight(!inPlaces);
  // The keyboard coming or going moves the bar and its answers (phone.css takes the bar's height from this one): an Allow that comes to
  // stand under the finger that pressed Send waits out its pause first (t-19310).
  useMovesCards(height);
  useRootMark('phone', !inPlaces);
  // Only an agent screen has a dock. It has no place bar and keeps its own footer.
  return (
    <div className={inPlaces ? 'contents' : 'phone'} style={!inPlaces && height ? { height, top: offset, ['--phone-height' as string]: `${height}px` } : undefined}>
      <WindowHeader className={navigation ? 'ide-bar page-frame__phonebar sticky top-0 z-10 border-b' : 'phone__top'} data-tip-below="" {...topDrag()}>{top}</WindowHeader>
      {navigation && <div className="phone-machine-tabs mx-auto w-full max-w-5xl">{navigation}</div>}
      <main {...focus} className="phone__main" aria-label={label}>{useContext(PhoneLinkRow)}<PublicReach variant="row" />
        {/* Safe mode's note, in the flow at the top: floating at the bottom it lay over the cards' buttons and the bar (t-395). */}
        {SAFE && <div className="border-b border-line bg-surface-1 px-3 py-1.5 text-xs text-muted"><SafeModeNote bar /></div>}
        {!(waitForView && initial) && children}</main>
      {!inPlaces && <PhoneNoticeSpace legacy />}
      {!inPlaces && (dock || bottom) && <div className="phone__foot">
        {dock}
        {bottom && <nav className="phone__bottom" aria-label={t('phone-nav')}>{bottom}</nav>}
      </div>}
    </div>
  );
}

// ADR-0161: what an agent is doing now, in one line, as the window's Agents list and desk tags say it. Only while it runs and works
// (`activity` is set only then, net/view.ts), and only while it holds no claimed board task: the window says the task there instead.
export function doingOf(boards: readonly BoardModel[] | undefined, max = 48): (a: AgentTileModel) => string | undefined {
  const tasksOf = new Map((boards ?? []).filter((board) => !board.writer).map((board) => [foldProjectId(board.projectId), board.tasks]));
  return (a) => {
    if (!a.activity || a.closed) return undefined;
    // Without a tile, agentDoing says only the claimed task it holds.
    if (agentDoing(a, (a.projectId && tasksOf.get(foldProjectId(a.projectId))) || [], undefined, max)) return undefined;
    return activityText(a.activity, max);
  };
}

export interface PhoneCommon {
  approvals: readonly ApprovalModel[];
  machines: readonly MachineModel[];
  // Left out in a viewer's window (ADR-0106): every request is shown read-only, with no answers.
  onResolve?: Resolve;
  // ADR-0061: whether a machine is known not to trust this browser's key yet (it reported whom it trusts, and not this one). Unknown
  // is not said: the machine decides either way.
  untrusted?: (node: string) => boolean;
  notice?: string;
  // ADR-0161: the project boards, so an agent's activity line shows only while it holds no claimed task. Absent: no task is known.
  boards?: readonly BoardModel[];
}

export const machineName = (machines: readonly MachineModel[], id: string) => machines.find((m) => m.id === id)?.name || id;
