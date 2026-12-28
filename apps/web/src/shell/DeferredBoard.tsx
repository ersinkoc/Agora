// A project's own pages (its tasks, Flow, Team, Workspaces, GitHub and settings) in a part of their own (t-15604): Home and the agents do
// not wait for them. A window opened at one asks for the part beside its own code (`main.tsx`); any other once it is drawn and idle.
import { deferredPart } from '../components/deferredPart';
import { ProjectDialogFrame } from './ProjectDialogFrame';

const pages = deferredPart(() => import('./boardProject'));

export const preloadBoard = pages.preload;
export const BoardTasks = pages.part('BoardTasks');
export const BoardProjectPage = pages.part('BoardProjectPage');
export const PhoneBoardTasks = pages.part('PhoneBoardTasks');
export const ProjectGitHub = pages.part('ProjectGitHub');
/** The project's dialog, over the page: until it is there, or if its file is gone, its frame stands with the project's name and a close. */
export const BoardView = pages.part('BoardView', { around: (content, { board, onClose, returnFocus }) =>
  <ProjectDialogFrame project={board.project} onClose={onClose} returnFocus={returnFocus}>{content}</ProjectDialogFrame> });
