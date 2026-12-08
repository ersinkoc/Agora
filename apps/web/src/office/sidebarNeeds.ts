// t-4478 (R6-4, the round 5 close audit's gap 4): since t-4267 the window never shows one request twice. While the shell's right sidebar
// is open its Needs you tab draws the requests, so the Office's campus column does not list them again: it says how many wait there, and
// that line opens the sidebar on Needs you. The window gives the way there while its sidebar is open (Console); anywhere else (the old
// frame, a phone, the sidebar closed) there is none and the column lists them as before.
import { createContext } from 'react';

export const SidebarNeeds = createContext<(() => void) | undefined>(undefined);
