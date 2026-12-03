import { useEffect, useRef, useState } from 'react';
import { ipc } from '@/lib/ipc/client';
import type { FileAction, FileEntry, LocalStatus, RepoId, StatusSection } from '@/lib/ipc/dto';

const fallbackDelay = 8000;

export function useLocalStatus(repoId: RepoId | undefined) {
  const [result, setResult] = useState<{ id: RepoId; snapshot?: LocalStatus; error?: boolean }>();
  const trigger = useRef<() => void>(() => undefined);
  useEffect(() => {
    if (!repoId) return;
    let active = true;
    let running = false;
    let rerun = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    function request() {
      if (!active) return;
      if (running) { rerun = true; return; }
      clearTimeout(timer);
      if (document.hidden) return;
      running = true;
      void ipc.localStatus(repoId!).then(snapshot => {
        if (active && snapshot.repository.repoId === repoId) setResult({ id: repoId!, snapshot });
      }).catch(() => {
        if (active) setResult(previous => ({ id: repoId!, snapshot: previous?.id === repoId ? previous?.snapshot : undefined, error: true }));
      }).finally(() => {
        running = false;
        if (!active) return;
        if (rerun) { rerun = false; request(); }
        else if (!document.hidden) timer = setTimeout(request, fallbackDelay);
      });
    }
    trigger.current = request;
    document.addEventListener('visibilitychange', request);
    window.addEventListener('focus', request);
    const listener = ipc.onInvalidated(update => {
      if (update.repoId === repoId && update.domains.includes('status')) request();
    }).catch(() => undefined);
    request();
    return () => {
      active = false;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', request);
      window.removeEventListener('focus', request);
      void listener.then(unlisten => unlisten?.());
      trigger.current = () => undefined;
    };
  }, [repoId]);
  const current = result?.id === repoId ? result : undefined;
  return { snapshot: current?.snapshot, error: current?.error, refresh: () => trigger.current() };
}

function FileSection({ title, section, staged, query, filter, blocked, change, open, select }: {
  title: string; section: StatusSection; staged: boolean; query: string; filter: string; blocked: boolean;
  change: (action: FileAction, files: FileEntry[]) => void; open: (file: FileEntry, reveal: boolean) => void; select: (file: FileEntry) => void;
}) {
  const action = staged ? 'unstage' : 'stage';
  const label = staged ? '取消暂存' : '暂存';
  const status = (file: FileEntry) => staged ? file.indexStatus : file.worktreeStatus;
  const eligible = (file: FileEntry) => status(file) !== 'U' && file.category !== 'submodule';
  const visible = section.files.filter(file => (filter === '' || status(file) === filter) &&
    `${file.displayPath} ${file.oldPath ?? ''}`.toLowerCase().includes(query.toLowerCase()));
  const all = section.files.filter(eligible);
  return <section className="status-section" aria-label={title}>
    <div className="file-actions"><h3>{title}（{section.files.length}）</h3>
      <button type="button" disabled={blocked || !all.length} onClick={() => change(action, all)}>全部{label}</button></div>
    <p className="muted">+{section.additions} / −{section.deletions}{section.unknownCount > 0 && ` · ${section.unknownCount} 个文件未计入行数`}</p>
    {visible.length === 0 ? <p className="muted">{section.files.length ? '没有符合筛选的文件' : '没有变更'}</p> : <ul className="status-files">
      {visible.map(file => <li key={file.fileId}>
        <code>{status(file)}</code>
        <button type="button" className="show-diff" title={file.displayPath} aria-label={`${title}差异 ${file.displayPath}`} onClick={() => select(file)}>{file.oldPath ? `${file.oldPath} → ` : ''}{file.displayPath}</button>
        {file.additions !== null && <small>+{file.additions} / −{file.deletions}</small>}
        <div className="file-actions">
          <button type="button" disabled={blocked || !eligible(file)} aria-label={`${label} ${file.displayPath}`} onClick={() => change(action, [file])}>{label}</button>
          {!staged && <button type="button" disabled={blocked || !eligible(file) || status(file) === 'R'} aria-label={`丢弃 ${file.displayPath}`} onClick={() => change('discard', [file])}>丢弃</button>}
          <button type="button" disabled={blocked || status(file) === 'D'} aria-label={`打开 ${file.displayPath}`} onClick={() => open(file, false)}>打开</button>
          <button type="button" disabled={blocked || status(file) === 'D'} aria-label={`定位 ${file.displayPath}`} onClick={() => open(file, true)}>定位</button>
        </div>
      </li>) }
    </ul>}
  </section>;
}

export function LocalStatusPanel({ snapshot, error, refresh, select }: { snapshot?: LocalStatus; error?: boolean; refresh: () => void; select: (file: FileEntry) => void }) {
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ text: string; error: boolean }>();
  const [pending, setPending] = useState<{ file: FileEntry; generation: number }>();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (pending) dialog.current?.showModal(); }, [pending]);
  const blocked = busy || Boolean(error) || Boolean(snapshot && snapshot.repository.operation.kind !== 'idle');
  async function run(operation: () => Promise<void>, changed: boolean) {
    setBusy(true);
    setMessage(undefined);
    try { await operation(); if (changed) setMessage({ text: '文件操作已完成。', error: false }); }
    catch { setMessage({ text: '未能确认操作完成。请刷新并核对文件状态或路径后重试。', error: true }); }
    finally { setBusy(false); if (changed) refresh(); }
  }
  function change(action: FileAction, files: FileEntry[]) {
    if (!snapshot || blocked) return;
    if (action === 'discard') { setPending({ file: files[0], generation: snapshot.repository.generation }); return; }
    void run(() => ipc.changeFiles({ repoId: snapshot.repository.repoId, generation: snapshot.repository.generation, action, fileIds: files.map(file => file.fileId), confirmed: false }), true);
  }
  function open(file: FileEntry, reveal: boolean) {
    if (!snapshot || blocked) return;
    void run(() => ipc.openFile(snapshot.repository.repoId, file.fileId, reveal), false);
  }
  function confirm() {
    dialog.current?.close();
    if (!snapshot || !pending || blocked || pending.generation !== snapshot.repository.generation) return;
    void run(() => ipc.changeFiles({ repoId: snapshot.repository.repoId, generation: pending.generation, action: 'discard', fileIds: [pending.file.fileId], confirmed: true }), true);
  }
  const common = { query: query.trim(), filter, blocked, change, open, select };
  return <div className="card"><h2>文件变更</h2>
    {error && <p role="alert" className="negative">读取文件状态失败。{snapshot && '下方为上次读取结果。'}请尝试刷新。</p>}
    {message && <p role={message.error ? 'alert' : 'status'} className={message.error ? 'negative' : undefined}>{message.text}</p>}
    {snapshot ? <><div className="file-actions"><label>搜索文件 <input type="search" value={query} onChange={event => setQuery(event.target.value)} /></label>
      <label>状态 <select aria-label="状态" value={filter} onChange={event => setFilter(event.target.value)}><option value="">全部</option>{['M','A','D','R','?','U','T','C'].map(value => <option key={value}>{value}</option>)}</select></label></div>
      <FileSection title="工作区" section={snapshot.worktree} staged={false} {...common} />
      <FileSection title="暂存区" section={snapshot.staged} staged {...common} /></> : !error && <p className="muted" role="status">正在读取状态…</p>}
    <dialog ref={dialog} aria-labelledby="discard-title" onClose={() => setPending(undefined)}>
      <h2 id="discard-title">确认丢弃文件变更</h2>
      <p>{pending?.file.displayPath}</p>
      <p>{pending?.file.worktreeStatus === '?' ? '将永久删除此未跟踪文件。' : '将用暂存区版本恢复此文件，不清除已暂存的内容。'}</p>
      {pending && snapshot?.repository.generation !== pending.generation && <p role="alert">状态已变更；请关闭后重新确认。</p>}
      <div className="file-actions"><button type="button" autoFocus onClick={() => dialog.current?.close()}>取消</button>
        <button type="button" disabled={blocked || snapshot?.repository.generation !== pending?.generation} onClick={confirm}>确认丢弃</button></div>
    </dialog>
  </div>;
}
