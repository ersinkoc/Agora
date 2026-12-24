import type { FeedbackInput, FeedbackOutcome } from '../net/previewFeedback';

interface ReviewState {
  instruction: string;
  /** Only the person's text, never an input to feedback or delivery. */
  escapedInstruction?: string;
  busy?: 'send' | 'status';
  statusError?: boolean;
  delivery?: {
    draft: symbol;
    input: FeedbackInput;
    label: string;
    outcome: FeedbackOutcome;
  };
}

// Wide and phone Preview can replace each other while a receipt is pending. The session keeps
// the person's note and the receipt identity. The frame, selection and destination picker stay in the mounted view.
export function createPreviewReviewSession() {
  let state: ReviewState = { instruction: '' };
  const listeners = new Set<() => void>();
  return {
    getSnapshot: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    update: (patch: Partial<ReviewState>) => {
      state = { ...state, ...patch };
      listeners.forEach((listener) => listener());
    },
  };
}

export type PreviewReviewSession = ReturnType<typeof createPreviewReviewSession>;
