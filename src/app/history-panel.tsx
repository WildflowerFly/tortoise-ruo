import { useEffect, useRef, useState } from 'react';
import { ipc } from '@/lib/ipc/client';
import type { CommitComparison, DiffRequest, HistoryCursor, HistoryDetail, HistoryRow, RepoSnapshot } from '@/lib/ipc/dto';

const errors: Record<string, string> = {
  snapshotExpired: '引用已变更，请重新读取后再操作。',
  worktreeDirty: '工作区或暂存区有修改。请先处理这些变更。',
  conflict: '反做遇到冲突，尚未提交。请先处理 Git 中正在进行的反做。',
  unknownResult: '结果无法确认。请先检查 HEAD 和仓库状态，不要直接重试。',
};
function errorText(error: unknown, fallback: string) {
  const code = typeof error === 'object' && error && 'code' in error ? String(error.code) : '';
  return errors[code] ?? fallback;
}
export function HistoryPanel({ repo, stale, refresh, choose, clear }: {
  repo: RepoSnapshot; stale: boolean; refresh: () => void;
  choose: (request: DiffRequest, trigger: HTMLElement) => void; clear: () => void;
}) {
  const [rows, setRows] = useState<HistoryRow[]>([]);
  const [next, setNext] = useState<HistoryCursor>();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [reload, setReload] = useState(0);
  const [detail, setDetail] = useState<HistoryDetail>();
  const [selection, setSelection] = useState<string[]>([]);
  const [comparison, setComparison] = useState<CommitComparison>();
  const [writing, setWriting] = useState(false);
  const [pending, setPending] = useState<{ oid: string; revert: boolean; snapshot: RepoSnapshot }>();
  const epoch = useRef(0), detailEpoch = useRef(0);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const token = ++epoch.current;
    ++detailEpoch.current;
    setLoading(true); setRows([]); setNext(undefined); setDetail(undefined); setSelection([]); setComparison(undefined);
    ipc.history(repo.repoId).then(page => {
      if (epoch.current === token) { setRows(page.rows); setNext(page.next ?? undefined); }
    }, failure => { if (epoch.current === token) setError(errorText(failure, '无法加载提交历史。')); })
      .finally(() => { if (epoch.current === token) setLoading(false); });
    return () => { ++epoch.current; ++detailEpoch.current; };
  }, [repo.repoId, repo.generation, reload]);
  useEffect(() => { if (pending) dialog.current?.showModal(); }, [pending]);
  async function more() {
    if (!next || loading) return;
    const token = epoch.current;
    setLoading(true); setError('');
    try {
      const page = await ipc.history(repo.repoId, next);
      if (token === epoch.current) { setRows(current => [...current, ...page.rows]); setNext(page.next ?? undefined); }
    } catch (failure) {
      if (token === epoch.current) { setNext(undefined); setError(errorText(failure, '无法加载下一页。')); }
    } finally { if (token === epoch.current) setLoading(false); }
  }
  async function show(oid: string) {
    const token = ++detailEpoch.current;
    setDetail(undefined); setComparison(undefined); setError(''); clear();
    try { const value = await ipc.commitDetail(repo.repoId, oid); if (token === detailEpoch.current) setDetail(value); }
    catch (failure) { if (token === detailEpoch.current) setError(errorText(failure, '无法读取提交详情。')); }
  }
  async function compare() {
    if (selection.length !== 2) return;
    const token = ++detailEpoch.current;
    setDetail(undefined); setComparison(undefined); setError(''); clear();
    try { const value = await ipc.compareCommits(repo.repoId, selection[0], selection[1]); if (token === detailEpoch.current) setComparison(value); }
    catch (failure) { if (token === detailEpoch.current) setError(errorText(failure, '无法比较所选提交。')); }
  }
  async function write() {
    if (!pending || writing || stale || pending.snapshot.generation !== repo.generation) return;
    dialog.current?.close(); setWriting(true); setError(''); setNotice('');
    try {
      await ipc.writeHistory({ repoId: repo.repoId, oid: pending.oid, generation: pending.snapshot.generation, expectedHead: pending.snapshot.head, confirmed: true }, pending.revert);
      setNotice(pending.revert ? '已创建反做提交。' : '已检出提交，HEAD 已分离。');
    } catch (failure) { setError(errorText(failure, 'Git 未完成操作；请核对仓库状态。')); }
    finally { setWriting(false); clear(); refresh(); setReload(value => value + 1); }
  }
  const changes = comparison ?? detail?.comparison;
  const canWrite = !stale && !writing && repo.operation.kind === 'idle';
  return <section className="card" aria-labelledby="history-title">
    <h2 id="history-title">提交历史</h2>
    <div className="file-actions"><button type="button" onClick={() => { setError(''); clear(); setReload(value => value + 1); }}>重新读取历史</button>
      <button type="button" onClick={() => void compare()} disabled={selection.length !== 2}>比较所选提交</button></div>
    {error && <p role="alert" className="negative">{error}</p>}
    {notice && <p role="status">{notice}</p>}
    {loading && <p role="status">正在加载历史…</p>}
    {!loading && rows.length === 0 && !error && <p>没有可显示的提交。</p>}
    <ol className="history-list" aria-label="拓扑顺序提交">
      {rows.map(row => <li key={row.oid}><label><input type="checkbox" aria-label={`选择 ${row.oid.slice(0, 12)}`} checked={selection.includes(row.oid)} disabled={selection.length === 2 && !selection.includes(row.oid)} onChange={event => {
        ++detailEpoch.current; const checked = event.target.checked;
        setSelection(current => checked ? [...current, row.oid] : current.filter(value => value !== row.oid)); setComparison(undefined);
      }} /></label><button type="button" onClick={() => void show(row.oid)}>{row.subject || '（无摘要）'} <code>{row.oid.slice(0, 12)}</code></button>
      <small>{row.author} · <time dateTime={row.authoredAt}>{new Date(row.authoredAt).toLocaleString()}</time></small></li>)}
    </ol>
    {next && <button type="button" disabled={loading} onClick={() => void more()}>加载下一页</button>}
    {detail && <section aria-label="提交详情">
      <h3>{detail.commit.subject || '（无摘要）'}</h3><code>{detail.commit.oid}</code>
      <dl><dt>作者</dt><dd>{detail.commit.author} &lt;{detail.authorEmail}&gt; · {detail.commit.authoredAt}</dd>
        <dt>提交者</dt><dd>{detail.committer} &lt;{detail.committerEmail}&gt; · {detail.committedAt}</dd>
        <dt>父提交</dt><dd>{detail.commit.parents.join('、') || '无（根提交）'}</dd></dl><pre className="commit-message">{detail.message}</pre>
      <div className="file-actions"><button type="button" disabled={!canWrite} onClick={() => setPending({ oid: detail.commit.oid, revert: false, snapshot: repo })}>检出提交</button>
        <button type="button" disabled={!canWrite || repo.head.kind === 'unborn' || detail.commit.parents.length > 1} onClick={() => setPending({ oid: detail.commit.oid, revert: true, snapshot: repo })}>反做提交</button></div>
      {detail.commit.parents.length > 1 && <p>合并提交按第一父节点显示文件差异；本界面不提供需显式选择主线的反做。</p>}
    </section>}
    {changes && <section aria-label="提交文件差异"><h3>文件差异</h3>
      {comparison && <p>两端快照：{selection[0]?.slice(0, 12)} → {selection[1]?.slice(0, 12)}</p>}
      <p>{changes.changes.files.length} 个文件 · +{changes.changes.additions} / −{changes.changes.deletions}{changes.changes.unknownCount ? ` · ${changes.changes.unknownCount} 个文件无行数` : ''}</p>
      <ul>{changes.changes.files.map(file => <li key={file.fileId}><button type="button" onClick={event => choose({ repoId: repo.repoId, fileId: file.fileId, source: file.source, snapshotId: changes.snapshotId }, event.currentTarget)}>{file.displayPath}</button></li>)}</ul></section>}
    <dialog ref={dialog} aria-labelledby="history-confirm" onClose={() => setPending(undefined)}><h2 id="history-confirm">{pending?.revert ? '确认反做提交' : '确认检出提交'}</h2>
      <p><code>{pending?.oid}</code></p><p>{pending?.revert ? 'Git 会尝试创建新的反做提交；遇到冲突会停在待解决状态。' : '这会进入 detached HEAD（分离 HEAD），不会移动已有分支。'}</p>
      {pending && pending.snapshot.generation !== repo.generation && <p role="alert">仓库已变化，请重新选择。</p>}
      <div className="file-actions"><button type="button" autoFocus onClick={() => dialog.current?.close()}>取消</button><button type="button" disabled={!canWrite || pending?.snapshot.generation !== repo.generation} onClick={() => void write()}>确认</button></div></dialog>
  </section>;
}
