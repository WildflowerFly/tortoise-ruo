import { useEffect, useRef, useState } from 'react';
import type { editor } from 'monaco-editor';
import type { DiffResult } from '@/lib/ipc/dto';
import { loadMonaco } from './monaco';

export function LocalDiff({ result }: { result: DiffResult }) {
  const mount = useRef<HTMLDivElement>(null);
  const instance = useRef<editor.IStandaloneDiffEditor | null>(null);
  const [mode, setMode] = useState<'split' | 'unified'>('split');
  const [collapse, setCollapse] = useState(false);
  const [error, setError] = useState(false);
  const [ready, setReady] = useState(false);
  const [difference, setDifference] = useState({ index: -1, count: 0 });
  const hasText = result.category === 'text';
  useEffect(() => {
    if (!hasText) return;
    let alive = true;
    let dispose: (() => void) | undefined;
    void loadMonaco().then(({ editor }) => {
      if (!alive || !mount.current) return;
      const diff = editor.createDiffEditor(mount.current, {
        automaticLayout: true, readOnly: true, originalEditable: false, renderSideBySide: true,
        useInlineViewWhenSpaceIsLimited: false, renderOverviewRuler: false, lineNumbers: 'on',
        glyphMargin: false, minimap: { enabled: false }, scrollBeyondLastLine: false,
        accessibilitySupport: 'auto', originalAriaLabel: result.old.label, modifiedAriaLabel: result.new.label,
      });
      const original = editor.createModel(result.old.content ?? '', result.language ?? 'plaintext');
      const modified = editor.createModel(result.new.content ?? '', result.language ?? 'plaintext');
      const root = document.documentElement;
      const updateTheme = () => editor.setTheme(root.dataset.theme === 'dark' ? 'vs-dark' : 'vs');
      const observer = new MutationObserver(updateTheme);
      observer.observe(root, { attributes: true, attributeFilter: ['data-theme'] });
      instance.current = diff;
      const subscription = diff.onDidUpdateDiff(() => setDifference({ index: -1, count: diff.getLineChanges()?.length ?? 0 }));
      dispose = () => { observer.disconnect(); subscription.dispose(); diff.dispose(); original.dispose(); modified.dispose(); instance.current = null; };
      updateTheme();
      diff.setModel({ original, modified });
      setReady(true);
    }).catch(() => { if (alive) setError(true); });
    return () => { alive = false; dispose?.(); };
  }, [hasText, result]);
  useEffect(() => {
    if (ready) instance.current?.updateOptions({ renderSideBySide: mode === 'split', hideUnchangedRegions: { enabled: collapse } });
  }, [mode, collapse, ready]);
  function jump(step: number) {
    const diff = instance.current;
    const changes = diff?.getLineChanges();
    if (!diff || !changes?.length) return;
    const next = difference.index < 0 ? (step < 0 ? changes.length - 1 : 0) : (difference.index + step + changes.length) % changes.length;
    const line = Math.max(1, changes[next].modifiedStartLineNumber);
    const modified = diff.getModifiedEditor();
    modified.setPosition({ lineNumber: line, column: 1 });
    modified.revealLineInCenter(line);
    setDifference({ index: next, count: changes.length });
  }
  return <div className="card local-diff">
    <h3>比较端点：{result.old.label} → {result.new.label}</h3>
    {result.summary && <p className="muted">{result.summary}</p>}
    {hasText && <>
      <div className="file-actions" aria-label="Diff 工具">
        <button type="button" aria-pressed={mode === 'split'} onClick={() => setMode('split')}>并排</button>
        <button type="button" aria-pressed={mode === 'unified'} onClick={() => setMode('unified')}>统一</button>
        <button type="button" aria-pressed={collapse} onClick={() => setCollapse(!collapse)}>折叠未变化行</button>
        <button type="button" disabled={!ready} onClick={() => instance.current?.getModifiedEditor().getAction('actions.find')?.run()}>查找</button>
        <button type="button" disabled={!difference.count} onClick={() => jump(-1)}>上一处差异</button>
        <button type="button" disabled={!difference.count} onClick={() => jump(1)}>下一处差异</button>
        <output aria-live="polite">{difference.index < 0 ? '' : `${difference.index + 1} / `}{difference.count} 处</output>
      </div>
      {error ? <p role="alert">编辑器加载失败，请重新选择文件。</p> : !ready && <p role="status">正在加载编辑器…</p>}
      <div className="diff-editor" ref={mount} aria-label="只读文件差异" />
    </>}
  </div>;
}
