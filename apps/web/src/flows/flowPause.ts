// ADR-0169 E. Never display an unknown word from the writer or use it as a message id.
const reasons = ['tasks', 'steps', 'checks', 'expired', 'lost', 'stopped', 'inconsistent', 'refused', 'confinement', 'checkout', 'start', 'untaken', 'not_allowed', 'earlier', 'timeout'] as const;
export type PauseReason = typeof reasons[number];

export function pauseReason(word?: string | null): PauseReason | undefined {
  return word ? reasons.find(reason => reason === word) : undefined;
}
