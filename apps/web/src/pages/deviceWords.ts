// The machine page's own words, in both languages: they come with its chunk, never with the sign-in or the window
// (docs/design/performance.md, "A rarely opened card brings its own words"). Importing this file adds them once.
import en from '../../../../locales/en/device.ftl?raw';
import tr from '../../../../locales/tr/device.ftl?raw';
import { addWords } from '../i18n';

addWords('en', en);
addWords('tr', tr);
