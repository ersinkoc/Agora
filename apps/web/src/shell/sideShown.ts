// Whether the place's second area (its list) is on screen beside the main area: the shell draws it unless it is folded (Ctrl B, a click
// on the place's icon), the place has none, or Machine health stands in it. Home's Overview reads it to leave out what its list shows.
import { createContext } from 'react';

export const SideShownContext = createContext(false);

// ADR-0024 Amendment D, move 2: whether Home's quiet right column is on screen holding "Finished or failed" (shell/homeSide.ts), so
// Home's Overview leaves that group out; whenever the column is not drawn the group is back in the main area.
export const EndedInSideContext = createContext(false);
