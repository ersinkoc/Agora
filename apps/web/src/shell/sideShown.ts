// Whether the place's second area (its list) is on screen beside the main area: the shell draws it unless it is folded (Ctrl B, a click
// on the place's icon), the place has none, or Machine health stands in it. Home's Overview reads it to leave out what its list shows.
import { createContext } from 'react';

export const SideShownContext = createContext(false);
