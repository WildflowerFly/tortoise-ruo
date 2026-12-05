import { useEffect, useState } from 'react';
import { ipc } from '@/lib/ipc/client';
import type { CachedRemoteBranches, RemoteBranch, RepoId } from '@/lib/ipc/dto';

export function RemoteBranches({ repoId, remote }: { repoId: RepoId; remote: string }) {
  const [snapshot, setSnapshot] = useState<CachedRemoteBranches>();
  const [query, setQuery] = useState('');
  const [error, setError] = useState('');
  const [reload, setReload] = useState(0);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    ipc.remoteBranches(repoId, remote).then(result => { if (active) setSnapshot(result); }, () => {
      if (active) { setSnapshot(undefined); setError('无法读取跟踪引用。此视图仅支持标准 Fetch 映射。'); }
    });
    return () => { active = false; };
  }, [repoId, remote, reload]);
  async function setUpstream(target: RemoteBranch) {
    const branch = snapshot?.tracking.branch;
    if (!branch || !target.source.oid || busy) return;
    setBusy(true); setError('');
    try { await ipc.setRemoteUpstream({ repoId, branch, remote, reference: target.source.reference, expectedOid: target.source.oid }); }
    catch { setError('未能设置上游。请刷新后再次确认本地分支和目标引用。'); }
    finally { setBusy(false); setReload(value => value + 1); }
  }
  const rows = snapshot?.branches.filter(branch => branch.source.reference.toLowerCase().includes(query.trim().toLowerCase()));
  const observed = snapshot?.branches[0]?.observedAt;
  const isLoading = !snapshot && !error;
  return <section aria-label={`远程跟踪分支 ${remote}`}>
    <h4>远程跟踪分支：{remote}</h4>
    <p className="muted">仅显示本地缓存，不代表服务器当前状态。{observed && `缓存读取时间：${new Date(Number(observed)).toLocaleString()}`}</p>
    {isLoading && <p role="status">正在读取跟踪分支…</p>}
    {error && <p role="alert" className="negative">{error}</p>}
    {snapshot && <>
      <dl><dt>当前本地分支</dt><dd>{snapshot.tracking.branch ?? '未处于本地分支'}</dd>
        <dt>上游</dt><dd>{snapshot.tracking.upstream ?? '未设置或无法解析'}</dd>
        <dt>Ahead / Behind（相对本地缓存）</dt><dd>{snapshot.tracking.ahead ?? '未知'} / {snapshot.tracking.behind ?? '未知'}</dd></dl>
      <label>筛选远程分支<input type="search" value={query} onChange={event => setQuery(event.target.value)} /></label>
      {!rows?.length && <p>没有匹配的本地跟踪分支。</p>}
      <ul>{rows?.map(branch => <li key={branch.source.reference} className="file-actions">
        <code>{branch.source.reference}</code>
        <button type="button" disabled={busy || !snapshot.tracking.canSetUpstream || snapshot.tracking.upstream === branch.tracking?.reference} onClick={() => void setUpstream(branch)}>将当前分支的上游设为 {branch.source.reference}</button>
      </li>)}</ul>
    </>}
  </section>;
}
