import { useEffect, useRef, useState } from 'react';
import type { AgentTileModel, ResumeAction } from '../model';
import { HUB_UNREACHABLE } from '../net/directory';

/** ADR-0060: Resume or Start again, and why it did not happen, per agent: the wide window's (Console) and the phone's (t-14000) through
 *  the same code. `onResume` answers a refusal's code, or nothing when it went through. */
export function useResume(onResume?: (agent: AgentTileModel, action: ResumeAction) => Promise<string | undefined>, linkLost = false) {
  // Read when the answer comes: an offline refusal then names this window's own lost link, not the machine (t-14000).
  const lost = useRef(linkLost);
  lost.current = linkLost;
  const [resumeError, setResumeError] = useState<{ id: string; code: string } | undefined>();
  const [resuming, setResuming] = useState<string | undefined>();
  const resumeGen = useRef(0);
  // The agent whose resume runs: a second click on it is ignored (audit F381), while another agent's click takes over, as before
  // (its tile's buttons are not disabled, so ignoring it would leave the click without an answer).
  const resumingRef = useRef<string | undefined>(undefined);
  useEffect(() => { resumeGen.current++; resumingRef.current = undefined; setResuming(undefined); setResumeError(undefined); }, [onResume]);
  useEffect(() => () => { resumeGen.current++; resumingRef.current = undefined; }, []);
  const resume = onResume ? (a: AgentTileModel, action: ResumeAction) => {
    if (resumingRef.current === a.id) return;
    resumingRef.current = a.id;
    const gen = ++resumeGen.current;
    setResumeError(undefined);
    setResuming(a.id);
    void onResume(a, action).then(
      (code) => {
        if (resumeGen.current !== gen) return;
        resumingRef.current = undefined; setResuming(undefined);
        if (code) setResumeError({ id: a.id, code: code === 'node.offline' && lost.current ? HUB_UNREACHABLE : code });
      },
      () => { if (resumeGen.current === gen) { resumingRef.current = undefined; setResuming(undefined); } },
    );
  } : undefined;
  return { resume, resuming, resumeError };
}
