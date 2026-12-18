import { t } from '../i18n';
import { Icon } from '../components/Icon';

// The "plugin" marker the window draws beside a plugin panel's name, in its pane bar and its tab (ADR-0114 decision 4), and above a
// message box that holds a plugin's text (Amendment B, B5): the window's own words, which no plugin can reach and no theme can restyle
// (the ADR-0113 floor, app.css `.plugin-mark`); "development" too for a plugin loaded from a local file.
export const pluginMarkWords = (dev: boolean) => dev ? `${t('plugin-marker')} · ${t('plugin-development')}` : t('plugin-marker');

// `compact`: only its icon, for a status-line segment where the words would take the room of the segment's own icon and text; the
// words stay in its tooltip (and the segment's accessible name carries them).
export function PluginMark({ dev, compact = false }: { dev: boolean; compact?: boolean }) {
  return (
    <span className={compact ? 'plugin-mark plugin-mark--compact' : 'plugin-mark'} data-plugin-mark="" title={pluginMarkWords(dev)}>
      <Icon name="puzzle" className="size-3" />
      {!compact && <>{t('plugin-marker')}{dev && <>{' '}<span className="plugin-mark__dev">{t('plugin-development')}</span></>}</>}
    </span>
  );
}
