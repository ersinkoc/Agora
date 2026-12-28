/** Whether an address opens a project's pages (`shell/DeferredBoard.tsx`), by its word of today or its old one (`net/placeAddress.ts`).
 *  Alone here, as the entry asks it too (t-15604). */
export const opensBoard = (hash: string): boolean => /^#\/(projects|board)(\/|$)/.test(hash);
