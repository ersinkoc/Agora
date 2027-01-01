// The words of Set up a flow, its editor and its templates, in both languages: they come with the dialog, never with the sign-in or the
// window (docs/design/performance.md, "A rarely opened card brings its own words"). Importing this file adds them once.
import en from '../../../../locales/en/flow-setup.ftl?raw';
import tr from '../../../../locales/tr/flow-setup.ftl?raw';
import { addWords } from '../i18n';

addWords('en', en);
addWords('tr', tr);
