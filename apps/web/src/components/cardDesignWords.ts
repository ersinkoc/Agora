// The words of the card design dialogs, in both languages: they come with CardThemes, never with the sign-in or the window
// (docs/design/performance.md, "A rarely opened card brings its own words"). Importing this file adds them once.
import en from '../../../../locales/en/card-design.ftl?raw';
import tr from '../../../../locales/tr/card-design.ftl?raw';
import { addWords } from '../i18n';

addWords('en', en);
addWords('tr', tr);
