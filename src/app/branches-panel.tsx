import { useEffect, useRef, useState, type FormEvent } from 'react';
import { ipc } from '@/lib/ipc/client';
import type { BranchEdit, BranchWrite, LocalBranch, RepoSnapshot } from '@/lib/ipc/dto';

const messages: Record<string, string> = {
  branchInUse: '该分支已被当前或其他工作树检出。',
  branchUnmerged: '该分支尚未合并到当前 HEAD，不能删除。',
  branchNameInvalid: '请输入有效的 Git 分支名。',
  worktreeDirty: '工作区或暂存区有修改，切换前请先处理。',
  snapshotExpired: '分支或仓库状态已变更，请重新读取后再操作。',
  unknownResult: '结果无法确认。请重新读取并核对分支，不要直接重试。',
};

export function BranchesPanel({ repo, stale, refresh }: { repo: RepoSnapshot; stale: boolean; refresh: () => void }) {
  const [branches, setBranches] = useState<LocalBranch[]>();
  const [loadedGeneration, setLoadedGeneration] = useState<number>();
  const [reload, setReload] = useState(0);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [pending, setPending] = useState<BranchWrite>();
  const dialog = useRef<HTMLDialogElement>(null);
  const action = useRef(false);
  useEffect(() => {
    let active = true;
    setLoading(true);
    ipc.localBranches(repo.repoId).then(value => {
      if (active) { setBranches(value); setLoadedGeneration(repo.generation); }
    }, () => {
      if (active) { setLoadedGeneration(undefined); setError('无法读取本地分支。'); }
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [repo.repoId, repo.generation, reload]);
  useEffect(() => { if (pending) dialog.current?.showModal(); }, [pending]);
  const canWrite = !stale && !loading && !busy && loadedGeneration === repo.generation && repo.operation.kind === 'idle';
  const currentOid = repo.head.kind === 'unborn' ? undefined : repo.head.oid;
  function request(name: string, edit: BranchEdit): BranchWrite {
    return { repoId: repo.repoId, generation: repo.generation, expectedHead: repo.head, name, edit };
  }
  async function submit(value: BranchWrite) {
    if (!canWrite || action.current || value.generation !== repo.generation) return;
    action.current = true; setBusy(true); setError(''); setNotice('');
    try {
      await ipc.editLocalBranch(value);
      setNotice(`${value.edit.kind === 'create' ? '已创建' : value.edit.kind === 'switch' ? '已切换到' : '已删除'}分支 ${value.name}。`);
      return true;
    } catch (reason) {
      const code = typeof reason === 'object' && reason && 'code' in reason ? String(reason.code) : '';
      setError(messages[code] ?? 'Git 未完成分支操作，请检查仓库状态。');
    } finally {
      action.current = false; setBusy(false); setLoadedGeneration(undefined); setReload(value => value + 1); refresh();
    }
  }
  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const name = String(data.get('name') ?? '');
    const start = String(data.get('start') ?? '').trim() || currentOid;
    if (!start) { setError('当前没有提交。请输入其他已有提交的完整哈希。'); return; }
    if (!/^(?:[a-fA-F0-9]{40}|[a-fA-F0-9]{64})$/.test(start)) { setError('请输入完整提交哈希。'); return; }
    if (await submit(request(name, { kind: 'create', start }))) form.reset();
  }
  return <section className="card" aria-labelledby="branches-title"><h2 id="branches-title">本地分支</h2>
    <button type="button" onClick={() => { setError(''); setLoadedGeneration(undefined); setReload(value => value + 1); refresh(); }}>重新读取分支</button>
    {loading && <p role="status">正在读取分支…</p>}
    {error && <p role="alert" className="negative">{error}</p>}
    {notice && <p role="status">{notice}</p>}
    {branches?.length === 0 && <p>没有本地分支。</p>}
    <ul aria-label="分支列表">{branches?.map(branch => <li key={branch.name}>
      <strong>{branch.name}</strong> <code title={branch.oid}>{branch.oid.slice(0, 12)}</code>
      <p>{branch.current ? '当前分支 · ' : branch.checkedOut ? '已在其他工作树检出 · ' : ''}{branch.upstream ? `上游：${branch.upstream}` : '未设置上游'}</p>
      <div className="file-actions"><button type="button" aria-label={`切换到 ${branch.name}`} disabled={!canWrite || branch.current || branch.checkedOut} onClick={() => void submit(request(branch.name, { kind: 'switch', oid: branch.oid }))}>切换</button>
      <button type="button" aria-label={`删除 ${branch.name}`} disabled={!canWrite || branch.current || branch.checkedOut || !currentOid} onClick={() => setPending(request(branch.name, { kind: 'delete', oid: branch.oid }))}>删除</button></div>
    </li>)}</ul>
    <form onSubmit={event => void create(event)}><h3>创建分支</h3>
      <label>分支名<input name="name" required disabled={busy} /></label>
      <label>起点提交（完整哈希）<input name="start" disabled={busy} placeholder={currentOid ? '留空使用当前 HEAD' : '填写已有提交的完整哈希'} /></label>
      <button type="submit" disabled={!canWrite}>创建分支</button>
    </form>
    <dialog ref={dialog} aria-labelledby="branch-delete-title" onClose={() => setPending(undefined)}>
      <h2 id="branch-delete-title">确认删除本地分支</h2>
      <p><strong>{pending?.name}</strong> {pending?.edit.kind === 'delete' && <code>{pending.edit.oid}</code>}</p>
      <p>仅删除已合并到当前 HEAD、且未在任何工作树检出的本地分支。远程分支不会被删除。</p>
      <div className="file-actions"><button type="button" autoFocus onClick={() => dialog.current?.close()}>取消</button>
      <button type="button" disabled={!canWrite || pending?.generation !== repo.generation} onClick={() => { if (pending) { dialog.current?.close(); void submit(pending); } }}>确认删除</button></div>
    </dialog>
  </section>;
}
