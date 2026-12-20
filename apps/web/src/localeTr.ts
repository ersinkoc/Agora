// Turkish, the window's words and the shared error words in one chunk (i18n.ts loads it when Turkish is chosen, t-12050): one chunk
// compresses the two files together, as the window's chunk did for errors.ftl before.
import web from '../../../locales/tr/web.ftl?raw';
import errors from '../../../locales/tr/errors.ftl?raw';

export const tr = { web, errors };
