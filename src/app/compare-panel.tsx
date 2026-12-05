import { useEffect, useRef, useState } from 'react';
import { LocalDiff } from '@/components/editor/LocalDiff';
import { ipc } from '@/lib/ipc/client';
import type { BranchComparison, ComparisonMode, DiffRequest, DiffResult, MergeStrategy, PreviewSummary, RepoSnapshot } from '@/lib/ipc/dto';

export function ComparePanel({ repository, choose, clear }: { repository: RepoSnapshot; choose: (request: DiffRequest, trigger: HTMLButtonElement) => void; clear: () => void }) {
  const { repoId, generation, head, operation } = repository;
  const [strategy, setStrategy] = useState<MergeStrategy>('allowFastForward');
  const [executing, setExecuting] = useState(false);
  const [notice, setNotice] = useState('');
  const [previewGeneration, setPreviewGeneration] = useState<number>();
  const [refs, setRefs] = useState<string[]>();
  const [base, setBase] = useState('');
  const [compare, setCompare] = useState('');
  const [mode, setMode] = useState<ComparisonMode>('mergeBase');
  const [result, setResult] = useState<BranchComparison>();
  const [error, setError] = useState('');
  const [preview, setPreview] = useState<PreviewSummary>();
  const [previewBusy, setPreviewBusy] = useState(false);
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
  function invalidate() { clear(); ++token.current; setBusy(false); setResult(undefined); setError(''); setPreview(undefined); setPreviewBusy(false); }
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
  async function simulate() {
    if (!result || previewBusy) return;
    const current = token.current;
    setError(''); setNotice(''); setPreview(undefined); setPreviewBusy(true);
    try {
      const value = await ipc.previewBranchMerge({ repoId, base, compare, mode }, result.baseOid, result.compareOid);
      if (current === token.current) { setPreview(value); setPreviewGeneration(generation); }
    } catch { if (current === token.current) setError('未能完成合并预览。请重新比较并检查仓库状态。'); }
    finally { if (current === token.current) setPreviewBusy(false); }
  }
  const canMerge = Boolean(preview && !preview.limitation && result && previewGeneration === generation && operation.kind === 'idle' && head.kind === 'branch' && head.reference === base && head.oid === result.baseOid);
  async function execute() {
    if (!canMerge || !result || executing) return;
    if (!window.confirm(`将 ${compare} (${result.compareOid.slice(0, 12)}) 合并到当前分支 ${base} (${result.baseOid.slice(0, 12)})？${preview?.conflictPaths.length ? '\\n预计存在冲突，可能需要在 Git 中继续处理。' : ''}`)) return;
    setExecuting(true); setError(''); setNotice('');
    try {
      await ipc.executeBranchMerge({ repoId, generation, base, baseOid: result.baseOid, source: compare, sourceOid: result.compareOid, strategy, confirmed: true });
      invalidate(); setNotice('已完成合并；请重新比较以查看结果。');
    } catch (cause) {
      const code = typeof cause === 'object' && cause !== null && 'code' in cause ? cause.code : undefined;
      invalidate();
      setError(code === 'conflict' ? '合并遇到冲突，Git 现场已保留。' : code === 'worktreeDirty' ? '工作区或暂存区不干净，未执行合并。' : '合并未确认完成，请检查仓库状态后重新比较。');
    } finally { setExecuting(false); }
  }
  const options = refs?.map(reference => <option key={reference}>{reference}</option>);
  return <section className="card" aria-labelledby="compare-controls">
    <h2 id="compare-controls">分支比较</h2>
    <p className="muted">远程跟踪引用来自本地缓存。改变选择后请重新比较。</p>
    <form onSubmit={event => { event.preventDefault(); void run(); }}><fieldset disabled={executing}>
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
    </fieldset></form>
    {notice && <p role="status">{notice}</p>}
    {(!refs && !error || busy) && <p role="status">正在读取比较数据…</p>}
    {refs?.length === 0 && <p>没有可比较的分支。</p>}
    {error && <p role="alert" className="negative">{error}</p>}
    {result && <>
      <p>{result.mergeBases.length === 0 ? '无共同祖先，仅显示两端快照。' : result.mergeBases.length > 1 ? '存在多个共同祖先，仅显示两端快照。' : result.mode === 'mergeBase' ? '共同祖先 → 对比分支' : '基准分支 → 对比分支'}</p>
      <p title={`${result.leftOid} → ${result.compareOid}`}><code>{result.leftOid.slice(0, 12)} → {result.compareOid.slice(0, 12)}</code></p>
      <p>基准独有 {result.baseOnly}；对比独有 {result.compareOnly}</p>
      <div className="file-actions"><button type="button" disabled={executing || previewBusy || result.mergeBases.length === 0} onClick={() => void simulate()}>预览合并</button></div>
      {previewBusy && <p role="status">正在隔离环境中预览…</p>}
      {preview && <section aria-label="合并预览结果"><h3>合并预览结果</h3>
        {preview.limitation ? <p role="status">{preview.limitation}</p> : preview.conflictPaths.length ? <><p>预计存在冲突，原仓库未修改。</p><ul>{preview.conflictPaths.map(path => <li key={path}>{path}</li>)}</ul></> :
          <><p>预览未发现冲突，预计变更 {preview.changedFiles} 个文件。{preview.additions !== null && preview.deletions !== null ? ` +${preview.additions} / −${preview.deletions}` : ' 包含无法统计行数的文件。'}</p>
            <ul>{preview.changedPaths.map((path, index) => <li key={index}>{path}</li>)}</ul></>}
        {!preview.limitation && <div className="file-actions">
          <label>合并策略<select value={strategy} disabled={executing || !canMerge} onChange={event => setStrategy(event.target.value as MergeStrategy)}>
            <option value="fastForwardOnly">仅快进</option><option value="allowFastForward">允许快进，否则三方合并</option><option value="mergeCommit">始终创建合并提交</option>
          </select></label>
          <button type="button" disabled={executing || !canMerge} onClick={() => void execute()}>执行合并</button>
          {!canMerge && <p className="muted">仅可向当前基准分支合并。仓库状态变化后须重新比较和预览。</p>}
        </div>}
      </section>}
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
