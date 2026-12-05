import { useEffect, useState } from 'react';
import { ipc } from '@/lib/ipc/client';
import type { CachedRemoteBranches, OnlineRemoteBranches, RemoteBranch, RepoId } from '@/lib/ipc/dto';

export function RemoteBranches({ repoId, remote, refreshKey, fetchBranch }: { repoId: RepoId; remote: string; refreshKey: number; fetchBranch?: (reference: string) => void }) {
  const [snapshot, setSnapshot] = useState<CachedRemoteBranches>();
  const [query, setQuery] = useState('');
  const [error, setError] = useState('');
  const [reload, setReload] = useState(0);
  const [busy, setBusy] = useState(false);
  const [online, setOnline] = useState<OnlineRemoteBranches>();
  const [querying, setQuerying] = useState(false);
  const [onlineError, setOnlineError] = useState('');
  useEffect(() => {
    let active = true;
    ipc.remoteBranches(repoId, remote).then(result => { if (active) setSnapshot(result); }, () => {
      if (active) { setSnapshot(undefined); setError('无法读取跟踪引用。此视图仅支持标准 Fetch 映射。'); }
    });
    return () => { active = false; };
  }, [repoId, remote, reload, refreshKey]);
  async function setUpstream(target: RemoteBranch) {
    const branch = snapshot?.tracking.branch;
    if (!branch || !target.source.oid || busy) return;
    setBusy(true); setError('');
    try { await ipc.setRemoteUpstream({ repoId, branch, remote, reference: target.source.reference, expectedOid: target.source.oid }); }
    catch { setError('未能设置上游。请刷新后再次确认本地分支和目标引用。'); }
    finally { setBusy(false); setReload(value => value + 1); }
  }
  async function queryServer() {
    if (querying) return;
    setQuerying(true); setOnlineError(''); setOnline(undefined);
    try { setOnline(await ipc.queryRemoteBranches(repoId, remote)); }
    catch (reason) {
      const code = typeof reason === 'object' && reason && 'code' in reason ? String(reason.code) : '';
      setOnlineError(code === 'authentication' ? '认证失败，请检查系统 Git 凭据或 SSH agent。'
        : code === 'network' ? '无法连接远程，请检查网络。'
          : code === 'timeout' ? '在线查询超时。'
            : code === 'pathUnsupported' ? '无法查询：远程地址或协议不受支持。'
              : '无法读取服务器分支。');
    } finally { setQuerying(false); }
  }
  const matches = (branch: RemoteBranch) => branch.source.reference.toLowerCase().includes(query.trim().toLowerCase());
  const rows = snapshot?.branches.filter(matches);
  const onlineRows = online?.branches.filter(matches);
  const observed = snapshot?.branches[0]?.observedAt;
  const isLoading = !snapshot && !error;
  return <section aria-label={`远程跟踪分支 ${remote}`}>
    <h4>远程跟踪分支：{remote}</h4>
    <label>筛选远程分支<input type="search" value={query} onChange={event => setQuery(event.target.value)} /></label>
    <p className="muted">本地缓存不代表服务器当前状态。{observed && `缓存读取时间：${new Date(Number(observed)).toLocaleString()}`}</p>
    {isLoading && <p role="status">正在读取跟踪分支…</p>}
    {error && <p role="alert" className="negative">{error}</p>}
    {snapshot && <>
      <dl><dt>当前本地分支</dt><dd>{snapshot.tracking.branch ?? '未处于本地分支'}</dd>
        <dt>上游</dt><dd>{snapshot.tracking.upstream ?? '未设置或无法解析'}</dd>
        <dt>Ahead / Behind（相对本地缓存）</dt><dd>{snapshot.tracking.ahead ?? '未知'} / {snapshot.tracking.behind ?? '未知'}</dd></dl>
      {!rows?.length && <p>没有匹配的本地跟踪分支。</p>}
      <ul>{rows?.map(branch => <li key={branch.source.reference} className="file-actions">
        <code>{branch.source.reference}</code>
        <button type="button" disabled={busy || !snapshot.tracking.canSetUpstream || snapshot.tracking.upstream === branch.tracking?.reference} onClick={() => void setUpstream(branch)}>将当前分支的上游设为 {branch.source.reference}</button>
      </li>)}</ul>
    </>}
    <section aria-label="在线分支">
      <h5>在线分支</h5>
      <p className="muted">仅查询所选远程，不会 Fetch，也不会更新本地引用或上游。</p>
      <button type="button" disabled={querying} onClick={() => void queryServer()}>查询在线分支</button>
      {querying && <p role="status">正在查询服务器…</p>}
      {onlineError && <p role="alert" className="negative">{onlineError}</p>}
      {online && <>
        <p>在线查询时间：{new Date(Number(online.observedAt)).toLocaleString()}</p>
        {!onlineRows?.length && <p>没有匹配的在线分支。</p>}
        <ul>{onlineRows?.map(branch => <li key={branch.source.reference}>
          <code>{branch.source.reference}</code> <code title={branch.source.oid ?? undefined}>{branch.source.oid?.slice(0, 12)}</code>{' '}
          <button type="button" disabled={!fetchBranch || branch.source.reference === 'refs/heads/HEAD'} onClick={() => fetchBranch?.(branch.source.reference)}>Fetch {branch.source.reference}</button>
        </li>)}</ul>
      </>}
    </section>
  </section>;
}
