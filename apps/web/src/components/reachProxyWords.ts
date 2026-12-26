// The public-name card's own words (t-15510), in both languages: they come with the card's chunk, never with the sign-in or the window
// (docs/design/performance.md, "A rarely opened card brings its own words"). Importing this file adds them once.
import en from '../../../../locales/en/reach-proxy.ftl?raw';
import tr from '../../../../locales/tr/reach-proxy.ftl?raw';
import { addWords } from '../i18n';

addWords('en', en);
addWords('tr', tr);
