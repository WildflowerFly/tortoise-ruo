import { useEffect, useRef, useState } from 'react';
import { LocalDiff } from '@/components/editor/LocalDiff';
import { ipc } from '@/lib/ipc/client';
import type { BranchComparison, ComparisonMode, DiffRequest, DiffResult, RepoId } from '@/lib/ipc/dto';

export function ComparePanel({ repoId, choose, clear }: { repoId: RepoId; choose: (request: DiffRequest, trigger: HTMLButtonElement) => void; clear: () => void }) {
  const [refs, setRefs] = useState<string[]>();
  const [base, setBase] = useState('');
  const [compare, setCompare] = useState('');
  const [mode, setMode] = useState<ComparisonMode>('mergeBase');
  const [result, setResult] = useState<BranchComparison>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [view, setView] = useState<'files' | 'commits'>('files');
  const [revision, setRevision] = useState(0);
  const token = useRef(0);
  useEffect(() => {
    let active = true;
    ipc.comparisonRefs(repoId).then(items => {
      if (!active) return;
      setRefs(items);
      setBase(current => items.includes(current) ? current : items[0] ?? '');
      setCompare(current => items.includes(current) ? current : items[1] ?? items[0] ?? '');
    }, () => { if (active) { setRefs(undefined); setError('无法读取比较引用，请重试。'); } });
    return () => { active = false; token.current++; };
  }, [repoId, revision]);
  function invalidate() { clear(); ++token.current; setBusy(false); setResult(undefined); setError(''); }
  async function run(left = base, right = compare) {
    if (!left || !right) return;
    invalidate();
    const current = token.current;
    setBusy(true);
    try {
      const value = await ipc.compareBranches({ repoId, base: left, compare: right, mode });
      if (current === token.current) setResult(value);
    } catch { if (current === token.current) setError('无法比较所选引用。请刷新引用后重试。'); }
    finally { if (current === token.current) setBusy(false); }
  }
  const options = refs?.map(reference => <option key={reference}>{reference}</option>);
  return <section className="card" aria-labelledby="compare-controls">
    <h2 id="compare-controls">分支比较</h2>
    <p className="muted">远程跟踪引用来自本地缓存。改变选择后请重新比较。</p>
    <form onSubmit={event => { event.preventDefault(); void run(); }}>
      <label>基准分支<select value={base} disabled={!refs?.length} onChange={event => { setBase(event.target.value); invalidate(); }}>{options}</select></label>
      <label>对比分支<select value={compare} disabled={!refs?.length} onChange={event => { setCompare(event.target.value); invalidate(); }}>{options}</select></label>
      <label>比较方式<select value={mode} onChange={event => { setMode(event.target.value === 'snapshots' ? 'snapshots' : 'mergeBase'); invalidate(); }}>
        <option value="mergeBase">共同祖先</option><option value="snapshots">两端快照</option>
      </select></label>
      <div className="file-actions">
        <button type="submit" disabled={busy || !base || !compare}>比较</button>
        <button type="button" disabled={busy || !base || !compare} onClick={() => { setBase(compare); setCompare(base); void run(compare, base); }}>交换并比较</button>
        <button type="button" onClick={() => { invalidate(); setRefs(undefined); setRevision(value => value + 1); }}>刷新引用</button>
      </div>
    </form>
    {(!refs && !error || busy) && <p role="status">正在读取比较数据…</p>}
    {refs?.length === 0 && <p>没有可比较的分支。</p>}
    {error && <p role="alert" className="negative">{error}</p>}
    {result && <>
      <p>{result.mergeBases.length === 0 ? '无共同祖先，仅显示两端快照。' : result.mergeBases.length > 1 ? '存在多个共同祖先，仅显示两端快照。' : result.mode === 'mergeBase' ? '共同祖先 → 对比分支' : '基准分支 → 对比分支'}</p>
      <p title={`${result.leftOid} → ${result.compareOid}`}><code>{result.leftOid.slice(0, 12)} → {result.compareOid.slice(0, 12)}</code></p>
      <p>基准独有 {result.baseOnly}；对比独有 {result.compareOnly}</p>
      <div className="file-actions"><button type="button" aria-pressed={view === 'files'} onClick={() => setView('files')}>文件视角</button>
        <button type="button" aria-pressed={view === 'commits'} onClick={() => setView('commits')}>提交视角</button></div>
      {view === 'files' ? <><p>{result.changes.files.length} 个文件，+{result.changes.additions} / −{result.changes.deletions}{result.changes.unknownCount ? `，${result.changes.unknownCount} 个文件无行统计` : ''}</p>
        <ul className="status-files">{result.changes.files.map(file => <li key={file.fileId}>
          <button type="button" title={file.displayPath} onClick={event => choose({ repoId, fileId: file.fileId, source: file.source, snapshotId: result.snapshotId }, event.currentTarget)}>{file.displayPath}</button>
          <code>{file.indexStatus}</code>{file.additions !== null && <small>+{file.additions} / −{file.deletions}</small>}
        </li>)}</ul></> : <>
        <p className="muted">每侧最多显示 50 条。</p>
        {([["基准独有提交", result.baseCommits], ["对比独有提交", result.compareCommits]] as const).map(([label, commits]) => <section key={label} aria-label={label}>
          <h3>{label}</h3>{commits.length ? <ol>{commits.map(oid => <li key={oid} title={oid}><code>{oid.slice(0, 12)}</code></li>)}</ol> : <p>无</p>}
        </section>)}
      </>}
    </>}
  </section>;
}

export function ComparisonDiff({ request }: { request: DiffRequest }) {
  const [result, setResult] = useState<DiffResult>();
  const [error, setError] = useState(false);
  useEffect(() => {
    let active = true;
    ipc.diff(request).then(value => { if (active) setResult(value); }, () => { if (active) setError(true); });
    return () => { active = false; };
  }, [request]);
  return <div className="card">
    {error ? <p role="alert" className="negative">无法读取固定快照，请重新比较。</p> : result ? <>
      <p>{result.summary}</p>
      {result.category === 'text' && <LocalDiff result={result} />}
    </> : <p role="status">正在读取固定快照…</p>}
  </div>;
}
