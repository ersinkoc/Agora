import { useRef, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { diffCut, hasLineCounts, lineTotals, namesAll, readDiff, type DiffFile, type DiffSource } from '../net/diff';
import { visible } from '../net/hidden';
import { Counts, StatusBadge } from './ChangesView';

const FILE_PAGE = 50;
type Preview = 'loading' | 'failed' | { files: DiffFile[]; missingFiles: boolean };

export function ChangeFilesDisclosure({ agent, load }: {
  agent: AgentTileModel;
  load: (agent: AgentTileModel) => Promise<DiffSource>;
}) {
  const [preview, setPreview] = useState<Preview>();
  const [limit, setLimit] = useState(FILE_PAGE);
  const requestId = useRef(0);
  const wasOpen = useRef(false);
  const fetchFiles = () => {
    const id = ++requestId.current;
    setPreview('loading');
    void load(agent).then((source) => {
      if (id !== requestId.current) return;
      const missingFiles = (typeof source !== 'string' && !!source.pathsCut) || (diffCut(source) && !namesAll(source));
      setPreview({ files: readDiff(source), missingFiles });
    }, () => { if (id === requestId.current) setPreview('failed'); });
  };
  return (
    <details className="px-3 pb-2" onToggle={(event) => {
      const open = event.currentTarget.open;
      if (open === wasOpen.current) return;
      wasOpen.current = open;
      if (open) fetchFiles();
      else {
        requestId.current++;
        setPreview(undefined);
        setLimit(FILE_PAGE);
      }
    }}>
      <summary className="w-fit cursor-pointer py-1 text-xs text-muted hover:text-ink">{t('changes-show-files')}</summary>
      {preview === 'loading' && <p role="status" className="m-0 py-2 text-xs text-muted">{t('changes-reading-files')}</p>}
      {preview === 'failed' && <div className="flex flex-wrap items-center gap-2">
        <p role="alert" className="m-0 text-xs text-danger">{t('changes-read-files-failed')}</p>
        <button type="button" className="kit-btn kit-btn--sm" onClick={fetchFiles}>{t('changes-read-files')}</button>
      </div>}
      {preview && typeof preview === 'object' && <ChangeFiles {...preview} limit={limit} more={() => setLimit(limit + FILE_PAGE)} />}
    </details>
  );
}

function ChangeFiles({ files, missingFiles, limit, more }: {
  files: DiffFile[];
  missingFiles: boolean;
  limit: number;
  more: () => void;
}) {
  const totals = lineTotals(files, missingFiles);
  return (
    <>
      <p className="m-0 py-1 text-xs text-muted">
        {t('changes-summary', { count: files.length })} {totals.counted > 0 && <Counts {...totals} />}
        {totals.incomplete && <> · {t(totals.counted > 0 ? 'changes-known-counts' : 'changes-counts-unavailable')}</>}
      </p>
      <ul className="m-0 list-none p-0">
        {files.slice(0, limit).map((file) => (
          <li key={file.path} className="flex min-w-0 items-center gap-2 py-1">
            <StatusBadge status={file.status} />
            <span className="min-w-0 flex-1 truncate font-mono text-xs" dir="ltr" title={visible(file.oldPath ? `${file.oldPath} → ${file.path}` : file.path)}>{visible(file.path)}</span>
            {hasLineCounts(file) ? <Counts {...file} />
              : <span className="flex-none text-xs text-muted">{t(file.binary ? 'changes-binary-mark' : 'changes-counts-unavailable')}</span>}
          </li>
        ))}
      </ul>
      {limit < files.length && <button type="button" className="kit-btn kit-btn--sm kit-btn--ghost" onClick={more}>{t('changes-more-files')}</button>}
    </>
  );
}
