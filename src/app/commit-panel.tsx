import { useEffect, useRef, useState } from 'react';
import { ipc } from '../lib/ipc/client';
import type { LocalStatus } from '../lib/ipc/dto';

export type CommitDraft = { summary: string; body: string };
const failureMessage: Record<string, string> = {
  commitIdentityMissing: 'Git 提交身份未设置。请配置 user.name 和 user.email 后重试。',
  snapshotExpired: '仓库状态已变更，请刷新后重新确认。',
  nothingStaged: '没有已暂存的变更。',
  unknownResult: '未能确认提交结果。请先检查仓库历史，避免重复提交。',
};

export function CommitPanel({ status, stale, draft, save, refresh }: {
  status?: LocalStatus; stale?: boolean; draft: CommitDraft; save: (draft: CommitDraft, onlyIf?: CommitDraft) => void; refresh: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ error: string } | { oid: string }>();
  const [confirmGeneration, setConfirmGeneration] = useState<number>();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (confirmGeneration !== undefined) dialog.current?.showModal(); }, [confirmGeneration]);
  const idle = !!status && !stale && status.repository.operation.kind === 'idle';
  const ready = idle && !busy && draft.summary.trim().length > 0;
  const normal = ready && !!status?.staged.files.length;
  const amendReady = ready && status?.repository.head.kind !== 'unborn';
  async function submit(amend: boolean) {
    if (!status || (amend ? !amendReady || confirmGeneration !== status.repository.generation : !normal)) return;
    dialog.current?.close();
    setBusy(true); setResult(undefined);
    try {
      const committed = await ipc.commit({ repoId: status.repository.repoId, generation: status.repository.generation, ...draft, confirmed: amend }, amend);
      save({ summary: '', body: '' }, draft);
      setResult(committed);
    } catch (failure) {
      const code = failure && typeof failure === 'object' && 'code' in failure ? String(failure.code) : '';
      setResult({ error: failureMessage[code] ?? 'Git 未完成提交。请检查 Git 钩子、签名配置或仓库状态后重试。' });
    } finally { setBusy(false); refresh(); }
  }
  return <section className="card" aria-labelledby="commit-title">
    <h2 id="commit-title">创建提交</h2>
    <form onSubmit={event => { event.preventDefault(); void submit(false); }}>
      <label>提交摘要<input value={draft.summary} onChange={event => save({ ...draft, summary: event.target.value })} disabled={busy} required maxLength={4096} /></label>
      <label>提交正文<textarea rows={3} value={draft.body} onChange={event => save({ ...draft, body: event.target.value })} disabled={busy} maxLength={16000} /></label>
      <div className="file-actions"><button type="submit" disabled={!normal}>提交暂存变更</button>
        <button type="button" disabled={!amendReady} onClick={() => setConfirmGeneration(status?.repository.generation)}>修订上次提交</button></div>
    </form>
    {result && ('error' in result ? <p role="alert" className="negative">{result.error}</p> : <p role="status">已提交 <code>{result.oid}</code></p>)}
    <dialog ref={dialog} aria-labelledby="amend-title" onClose={() => setConfirmGeneration(undefined)}>
      <h2 id="amend-title">确认修订上次提交</h2>
      <p>这会替换当前 HEAD 提交。若该提交已共享，其他协作者的历史可能不再与本地一致。</p>
      {confirmGeneration !== status?.repository.generation && <p role="alert">仓库状态已改变，请重新确认。</p>}
      <div className="file-actions"><button type="button" autoFocus onClick={() => dialog.current?.close()}>取消</button>
        <button type="button" disabled={!amendReady || confirmGeneration !== status?.repository.generation} onClick={() => void submit(true)}>确认修订</button></div>
    </dialog>
  </section>;
}
