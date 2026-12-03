import { useEffect, useState } from 'react';
import { LocalDiff } from '@/components/editor/LocalDiff';
import { ipc } from '@/lib/ipc/client';
import type { DiffResult, FileEntry, RepoId } from '@/lib/ipc/dto';

function DiffWithHunks({ result, reload }: { result: DiffResult; reload: () => void }) {
  const [selection, setSelection] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const stale = error === '此差异已经过期，请重新读取后选择。';
  const label = result.request.source.kind === 'staged' ? '取消暂存所选块' : '暂存所选块';
  async function apply() {
    setBusy(true); setError('');
    try { await ipc.changeHunks({ request: result.request, hunkIds: selection }); reload(); }
    catch (failure) {
      const code = failure && typeof failure === 'object' && 'code' in failure ? failure.code : undefined;
      setError(code === 'snapshotExpired' ? '此差异已经过期，请重新读取后选择。' : code === 'pathUnsupported' ? '此文件不支持块级更新，请使用文件级操作。' : '无法确认暂存区已更新，请刷新后核对。');
    } finally { setBusy(false); }
  }
  return <><LocalDiff result={result} />
    {result.hunks.length > 0 ? <fieldset className="card"><legend>选择差异块</legend>
      <ul>{result.hunks.map((hunk, index) => <li key={hunk.hunkId}><label><input type="checkbox" disabled={busy || stale}
        checked={selection.includes(hunk.hunkId)} onChange={event => setSelection(event.target.checked ? [...selection, hunk.hunkId] : selection.filter(id => id !== hunk.hunkId))} />
        块 {index + 1} · 旧 {hunk.oldStart}（{hunk.oldCount} 行）→ 新 {hunk.newStart}（{hunk.newCount} 行）</label></li>)}</ul>
      <div className="file-actions"><button type="button" disabled={!selection.length || busy || stale} onClick={() => void apply()}>{label}</button>
      {error && <button type="button" onClick={reload}>重新读取差异</button>}</div>
      {error && <p role="alert" className="negative">{error}</p>}
    </fieldset> : <p className="muted">此差异没有可单独暂存的文本块；可使用文件级操作。</p>}
  </>;
}

export function DiffPanel({ file, repoId, revision, refresh }: { file: FileEntry | null; repoId: RepoId; revision: number; refresh: () => void }) {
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
    {!current ? <p role="status">正在读取差异…</p> : current.result ? <DiffWithHunks key={current.result.request.snapshotId} result={current.result} reload={() => { refresh(); setAttempt(value => value + 1); }} /> :
      <div className="card"><p role="alert">无法读取这份差异，文件可能已变更。</p><button type="button" onClick={() => setAttempt(attempt + 1)}>重新读取</button></div>}
  </>;
}
