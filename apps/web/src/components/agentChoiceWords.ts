// Only the opened picker brings its words; the menu's short action stays in web.ftl.
import en from '../../../../locales/en/agent-choice.ftl?raw';
import tr from '../../../../locales/tr/agent-choice.ftl?raw';
import { addWords } from '../i18n';
addWords('en', en);
addWords('tr', tr);
