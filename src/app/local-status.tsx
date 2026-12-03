import { useEffect, useRef, useState } from 'react';
import { ipc } from '@/lib/ipc/client';
import type { LocalStatus, RepoId, StatusSection } from '@/lib/ipc/dto';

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

function FileSection({ title, section, staged }: { title: string; section: StatusSection; staged: boolean }) {
  return <section className="status-section" aria-label={title}>
    <h3>{title}（{section.files.length}）</h3>
    <p className="muted">+{section.additions} / −{section.deletions}{section.unknownCount > 0 && ` · ${section.unknownCount} 个文件未计入行数`}</p>
    {section.files.length === 0 ? <p className="muted">没有变更</p> : <ul className="status-files">
      {section.files.map(file => <li key={file.fileId}>
        <code>{staged ? file.indexStatus : file.worktreeStatus}</code>
        <span title={file.displayPath}>{file.oldPath ? `${file.oldPath} → ` : ''}{file.displayPath}</span>
        {file.additions !== null && <small>+{file.additions} / −{file.deletions}</small>}
      </li>)}
    </ul>}
  </section>;
}

export function LocalStatusPanel({ snapshot, error }: { snapshot?: LocalStatus; error?: boolean }) {
  return <div className="card"><h2>文件变更</h2>
    {error && <p role="alert" className="negative">读取文件状态失败。{snapshot && '下方为上次读取结果。'}请尝试刷新。</p>}
    {snapshot ? <><FileSection title="工作区" section={snapshot.worktree} staged={false} />
      <FileSection title="暂存区" section={snapshot.staged} staged /></> : !error && <p className="muted" role="status">正在读取状态…</p>}
  </div>;
}
