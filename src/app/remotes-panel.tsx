import { useEffect, useRef, useState } from 'react';
import { ipc } from '@/lib/ipc/client';
import { RemoteBranches } from './remote-branches';
import type { RemoteEditAction, RemoteRemovalImpact, RemoteSummary, RepoId, TaskKey, TaskPhase } from '@/lib/ipc/dto';

type FetchBatch = { stop: boolean; key?: TaskKey };
type Form = { kind: 'add' | 'fetchUrl' | 'pushUrl'; name: string };
const labels: Record<RemoteSummary['connection'], string> = { unknown: '未验证', reachable: '可连接', unreachable: '不可连接', authenticationRequired: '需要认证' };

const phases: Record<TaskPhase, string> = { queued: '排队中', preparing: '准备中', writing: '正在获取', succeeded: '已完成', failed: '失败', cancelled: '已取消', conflict: '冲突', partial: '部分完成', unknownResult: '结果未知，请刷新检查' };
const activePhase = (phase: TaskPhase) => phase === 'queued' || phase === 'preparing' || phase === 'writing';

export function RemotesPanel({ repoId, refreshKey }: { repoId: RepoId; refreshKey: number }) {
  const [items, setItems] = useState<RemoteSummary[]>();
  const [selectedRemote, setSelectedRemote] = useState<string>();
  const [form, setForm] = useState<Form>();
  const [url, setUrl] = useState('');
  const [busy, setBusy] = useState(false);
  const [reload, setReload] = useState(0);
  const [error, setError] = useState('');
  const [fetching, setFetching] = useState(false);
  const [canCancel, setCanCancel] = useState(false);
  const [fetchResults, setFetchResults] = useState<Record<string, string>>({});
  const batch = useRef<FetchBatch | null>(null);
  useEffect(() => () => { if (batch.current) batch.current.stop = true; }, []);

  async function fetchRemotes(names: string[], source: string | null = null) {
    if (batch.current || names.length === 0) return;
    const running: FetchBatch = { stop: false };
    batch.current = running;
    setFetching(true); setCanCancel(true);
    setFetchResults(Object.fromEntries(names.map(name => [name, '等待开始'])));
    const mark = (name: string, message: string) => setFetchResults(previous => ({ ...previous, [name]: message }));
    try {
      for (const name of names) {
        if (running.stop) { mark(name, '未开始（已取消）'); continue; }
        try {
          const key = await ipc.startRemoteFetch(repoId, name, source);
          running.key = key;
          if (running.stop) await ipc.cancelOperation(key).catch(() => undefined);
          while (true) {
            const update = await ipc.getOperation(key);
            const code = update.error?.code;
            const description = code === 'authentication' ? '认证失败' : code === 'network' ? '网络连接失败' : code === 'timeout' ? '超时' : phases[update.phase];
            mark(name, description);
            setCanCancel(!running.stop && (update.cancellable || names.indexOf(name) < names.length - 1));
            if (!activePhase(update.phase)) break;
            await new Promise(resolve => setTimeout(resolve, 200));
          }
        } catch { mark(name, '无法确认状态，请刷新后检查'); }
        finally { delete running.key; }
      }
    } finally {
      batch.current = null;
      setCanCancel(false); setFetching(false); setReload(value => value + 1);
    }
  }

  function stopFetch() {
    if (!batch.current) return;
    batch.current.stop = true;
    setCanCancel(false);
    if (batch.current.key) void ipc.cancelOperation(batch.current.key).catch(() => undefined);
  }
  useEffect(() => {
    let active = true;
    setItems(undefined);
    ipc.remotes(repoId).then(result => { if (active) setItems(result); }, () => { if (active) setError('无法读取远程配置。'); });
    return () => { active = false; };
  }, [repoId, refreshKey, reload]);
  const [removal, setRemoval] = useState<{ name: string; impact: RemoteRemovalImpact }>();
  const [dialog, setDialog] = useState<HTMLDialogElement | null>(null);
  useEffect(() => { if (removal && dialog && !dialog.open) dialog.showModal(); }, [removal, dialog]);
  function startForm(next: Form) { setError(''); setUrl(''); setForm(next); }
  async function edit(name: string, action: RemoteEditAction) {
    setBusy(true); setError('');
    try {
      await ipc.editRemote({ repoId, name, action });
      setForm(undefined); setUrl('');
    } catch (failure) {
      const key = failure && typeof failure === 'object' && 'messageKey' in failure ? failure.messageKey : '';
      setError(key === 'remote.urlInvalid' ? '请输入不含凭据的 HTTPS 或 SSH 地址。' : key === 'remote.removalExpired' ? '受影响的引用已改变，请重新查看删除预览。' : '无法确认远程配置操作成功，请检查刷新后的配置。');
    } finally { setBusy(false); setReload(value => value + 1); }
  }
  async function preview(name: string) {
    setBusy(true); setError('');
    try { setRemoval({ name, impact: await ipc.previewRemoteRemoval(repoId, name) }); }
    catch { setError('无法安全预览删除。请检查自定义 Fetch 映射或远程配置是否已变更。'); }
    finally { setBusy(false); }
  }
  const selected = items?.find(item => selectedRemote === item.name) ?? items?.find(item => item.default) ?? items?.[0];
  return <section className="card" aria-labelledby="remotes-title">
    <h2 id="remotes-title">远程仓库</h2>
    <div className="file-actions"><button type="button" disabled={busy || !items} onClick={() => startForm({ kind: 'add', name: '' })}>新增远程</button>
      <button type="button" disabled={busy} onClick={() => { setError(''); setReload(value => value + 1); }}>刷新本地配置</button>
      <button type="button" disabled={busy || fetching || !items?.length} onClick={() => void fetchRemotes(items?.map(item => item.name) ?? [])}>Fetch 全部远程</button>
      {fetching && <button type="button" disabled={!canCancel} onClick={stopFetch}>取消安全阶段</button>}</div>
    {Object.keys(fetchResults).length > 0 && <ul aria-label="Fetch 结果" aria-live="polite">{Object.entries(fetchResults).map(([name, result]) => <li key={name}>{name}：{result}</li>)}</ul>}
    {error && <p role="alert" className="negative">{error}</p>}
    {!items && !error && <p role="status">正在读取远程配置…</p>}
    {items?.length === 0 && <p>未配置远程仓库，不能同步。</p>}
    {items?.map(remote => <section key={remote.name} aria-label={`远程 ${remote.name}`}>
      <h3>{remote.name}{remote.default ? '（默认）' : ''}</h3>
      <dl><dt>Fetch URL</dt><dd>{remote.fetchUrl ?? '未配置'}</dd><dt>Push URL</dt><dd>{remote.pushUrl ?? '未配置'}</dd>
        <dt>连接状态</dt><dd>{labels[remote.connection] ?? '未验证'}</dd><dt>最近联系</dt><dd>{remote.lastContactAt ?? '尚无记录'}</dd></dl>
      <div className="file-actions">
        <button type="button" disabled={busy || fetching} onClick={() => void fetchRemotes([remote.name])}>Fetch {remote.name}</button>
        <button type="button" disabled={busy} onClick={() => startForm({ kind: 'fetchUrl', name: remote.name })}>修改 Fetch URL</button>
        <button type="button" disabled={busy} onClick={() => startForm({ kind: 'pushUrl', name: remote.name })}>修改 Push URL</button>
        <button type="button" disabled={busy || remote.default} onClick={() => void edit(remote.name, { kind: 'default' })}>设为默认</button>
        <button type="button" disabled={busy} onClick={() => void preview(remote.name)}>移除远程</button>
      </div>
    </section>)}
    {selected && <><label>浏览远程分支<select value={selected.name} onChange={event => setSelectedRemote(event.target.value)}>
      {items?.map(item => <option key={item.name} value={item.name}>{item.name}</option>)}
    </select></label><RemoteBranches key={selected.name} repoId={repoId} remote={selected.name} refreshKey={reload} fetchBranch={busy || fetching ? undefined : reference => void fetchRemotes([selected.name], reference)} /></>}
    {form && <form onSubmit={event => { event.preventDefault(); void edit(form.name, { kind: form.kind, url }); }}>
      <h3>{form.kind === 'add' ? '新增远程' : `替换 ${form.name} 的 ${form.kind === 'fetchUrl' ? 'Fetch' : 'Push'} URL`}</h3>
      {form.kind === 'add' && <label>远程名称<input required maxLength={100} value={form.name} onChange={event => setForm({ ...form, name: event.target.value })} disabled={busy} /></label>}
      <label>新地址<input type="text" required autoComplete="off" spellCheck={false} maxLength={2048} value={url} onChange={event => setUrl(event.target.value)} disabled={busy} /></label>
      <p className="muted">仅修改本地配置，不会连接远端。请勿填入口令或令牌。</p>
      <div className="file-actions"><button type="submit" disabled={busy}>保存远程配置</button>
        <button type="button" disabled={busy} onClick={() => { setForm(undefined); setUrl(''); }}>取消修改</button></div>
    </form>}
    <dialog ref={setDialog} aria-labelledby="remove-remote-title" onClose={() => setRemoval(undefined)}>
      <h2 id="remove-remote-title">确认移除远程 {removal?.name}</h2>
      <p>只删除本地配置和跟踪引用，不会删除服务器上的分支。</p>
      <h3>受影响的本地分支</h3><ul>{removal?.impact.branches.length ? removal.impact.branches.map(branch => <li key={branch}>{branch}</li>) : <li>无</li>}</ul>
      <h3>将删除的跟踪引用</h3><ul>{removal?.impact.trackingRefs.length ? removal.impact.trackingRefs.map(reference => <li key={reference}>{reference}</li>) : <li>无</li>}</ul>
      <div className="file-actions"><button type="button" autoFocus onClick={() => dialog?.close()}>取消</button>
        <button type="button" disabled={busy || !removal} onClick={() => { if (removal) { dialog?.close(); void edit(removal.name, { kind: 'remove', impact: removal.impact }); } }}>确认移除</button></div>
    </dialog>
  </section>;
}
