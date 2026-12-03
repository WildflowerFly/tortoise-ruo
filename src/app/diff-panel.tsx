import { useEffect, useState } from 'react';
import { LocalDiff } from '@/components/editor/LocalDiff';
import { ipc } from '@/lib/ipc/client';
import type { DiffResult, FileEntry, RepoId } from '@/lib/ipc/dto';

export function DiffPanel({ file, repoId, revision }: { file: FileEntry | null; repoId: RepoId; revision: number }) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<{ revision: number; attempt: number; result: DiffResult | null }>();
  useEffect(() => {
    if (!file) return;
    let alive = true;
    void ipc.diff({ repoId, fileId: file.fileId, source: file.source, snapshotId: '' })
      .then(result => {
        if (alive) setState({ revision, attempt, result: result.request.repoId === repoId && result.request.fileId === file.fileId && result.request.source.kind === file.source.kind ? result : null });
      }).catch(() => { if (alive) setState({ revision, attempt, result: null }); });
    return () => { alive = false; };
  }, [file, repoId, revision, attempt]);
  if (!file) return <p className="muted">从工作区或暂存区选择文件以查看差异。</p>;
  const current = state?.revision === revision && state.attempt === attempt ? state : undefined;
  return <>
    <p className="repository-path">{file.oldPath ? `${file.oldPath} → ` : ''}{file.displayPath}</p>
    {!current ? <p role="status">正在读取差异…</p> : current.result ? <LocalDiff key={current.result.request.snapshotId} result={current.result} /> :
      <div className="card"><p role="alert">无法读取这份差异，文件可能已变更。</p><button type="button" onClick={() => setAttempt(attempt + 1)}>重新读取</button></div>}
  </>;
}
