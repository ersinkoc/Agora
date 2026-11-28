import { t } from '../i18n';
import { Icon } from '../components/Icon';

// The "plugin" marker the window draws beside a plugin panel's name, in its pane bar and its tab (ADR-0114 decision 4), and above a
// message box that holds a plugin's text (Amendment B, B5): the window's own words, which no plugin can reach and no theme can restyle
// (the ADR-0113 floor, app.css `.plugin-mark`); "development" too for a plugin loaded from a local file.
export function PluginMark({ dev }: { dev: boolean }) {
  return (
    <span className="plugin-mark" data-plugin-mark="" title={dev ? `${t('plugin-marker')} · ${t('plugin-development')}` : t('plugin-marker')}>
      <Icon name="puzzle" className="size-3" />{t('plugin-marker')}{dev && <>{' '}<span className="plugin-mark__dev">{t('plugin-development')}</span></>}
    </span>
  );
}
