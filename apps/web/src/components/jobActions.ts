// What the window may do with a machine's jobs (ADR-0197, t-12005), apart from their view (MachineJobs.tsx), which loads only where a
// machine draws its jobs (DeferredMachineJobs.tsx, t-12050): App and the gallery provide these without loading it.
import { createContext } from 'react';

/** What the window may do with a job: read its output (anyone who sees it; the hub decides), cancel it (the owner's window only). */
export interface JobActions {
  tail?: (node: string, jobId: string) => Promise<{ tail: string; cut: boolean }>;
  cancel?: (node: string, jobId: string) => Promise<void>;
}
export const JobActionsContext = createContext<JobActions>({});

/** The agent a job is of, as the window names it, and where its link goes; undefined once it has left the fleet. */
export type JobAgent = (agentId: string) => { name: string; href?: string; open?: () => void } | undefined;
