import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { ArrowLeft, FolderGit2, GitBranch, GitCompareArrows, History, List, RefreshCw, Server, Settings } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { EditorWorker, loadMonaco } from '@/components/editor/monaco';

const pages = [
  ['仓库', FolderGit2], ['文件变更', List], ['历史', History], ['分支', GitBranch],
  ['远程', Server], ['比较与合并', GitCompareArrows], ['设置', Settings],
] as const;
type Page = typeof pages[number][0];
type Theme = 'light' | 'dark' | 'system';
type Sizes = [number, number];
const defaults: Sizes = [208, 300];
const ranges = [[176, 260], [240, 420]] as const;
function stored(key: string) { try { return localStorage.getItem(key); } catch { return null; } }
function save(key: string, value: string) { try { localStorage.setItem(key, value); } catch { /* storage may be unavailable */ } }
function clamp(value: number, min: number, max: number) { return Math.max(min, Math.min(max, value)); }
function widths(page: Page): Sizes {
  const [nav, list] = (stored(`gitjun.width.${page}`) ?? '').split(',').map(Number);
  return [clamp(nav || defaults[0], ...ranges[0]), clamp(list || defaults[1], ...ranges[1])];
}

function Divider({ name, controls, value, min, max, reset, change }: {
  name: string; controls: string; value: number; min: number; max: number; reset: () => void; change: (n: number) => void;
}) {
  const drag = useRef<{ x: number; value: number } | null>(null);
  function resize(event: KeyboardEvent) {
    const next = { ArrowLeft: value - 8, ArrowRight: value + 8, Home: min, End: max }[event.key];
    if (next === undefined) return;
    event.preventDefault(); change(next);
  }
  function start(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0) return;
    event.currentTarget.focus();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { x: event.clientX, value };
  }
  return <div className="divider" role="separator" tabIndex={0} aria-label={name} aria-controls={controls}
    aria-orientation="vertical" aria-valuemin={min} aria-valuemax={max} aria-valuenow={value}
    onKeyDown={resize} onDoubleClick={reset} onPointerDown={start}
    onPointerMove={event => drag.current && change(drag.current.value + event.clientX - drag.current.x)}
    onLostPointerCapture={() => { drag.current = null; }} />;
}

export function App() {
  const [page, setPage] = useState<Page>('仓库');
  const [detail, setDetail] = useState(false);
  const [sizes, setSizes] = useState<Sizes>(() => widths('仓库'));
  const [width, setWidth] = useState(window.innerWidth);
  const [theme, setTheme] = useState<Theme>(() => {
    const value = stored('gitjun.theme');
    return value === 'light' || value === 'dark' ? value : 'system';
  });
  const [feedback, setFeedback] = useState({ text: '空闲', error: false });
  const [opening, setOpening] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const menu = useRef<HTMLDetailsElement>(null);
  const menuTrigger = useRef<HTMLElement>(null);
  const openButton = useRef<HTMLButtonElement>(null);
  const modalTrigger = useRef<HTMLElement | null>(null);
  const detailTitle = useRef<HTMLHeadingElement>(null);
  const detailButton = useRef<HTMLButtonElement>(null);
  const dialogTitle = useId();

  useLayoutEffect(() => {
    const query = matchMedia('(prefers-color-scheme: dark)');
    const apply = () => { document.documentElement.dataset.theme = theme === 'system' ? (query.matches ? 'dark' : 'light') : theme; };
    apply(); query.addEventListener('change', apply);
    return () => query.removeEventListener('change', apply);
  }, [theme]);
  useEffect(() => {
    const resize = () => setWidth(window.innerWidth);
    window.addEventListener('resize', resize);
    return () => window.removeEventListener('resize', resize);
  }, []);
  useEffect(() => {
    const dismiss = (event: MouseEvent) => { if (menu.current && !event.composedPath().includes(menu.current)) menu.current.open = false; };
    document.addEventListener('click', dismiss);
    return () => document.removeEventListener('click', dismiss);
  }, []);
  useLayoutEffect(() => { if (detail) detailTitle.current?.focus(); }, [detail]);

  function select(next: Page) {
    setPage(next); setSizes(widths(next)); setDetail(false);
  }
  function showOpen(trigger: HTMLElement | null) {
    if (!dialog.current || dialog.current.open) return;
    modalTrigger.current = trigger;
    dialog.current.showModal();
  }
  function refresh() { setFeedback({ text: '当前没有已打开的仓库', error: false }); }
  useEffect(() => {
    function shortcut(event: globalThis.KeyboardEvent) {
      if (dialog.current?.open) return;
      if (event.key === 'Escape' && menu.current?.open) {
        menu.current.open = false; menuTrigger.current?.focus(); return;
      }
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
      if (event.key.toLowerCase() === 'o') { event.preventDefault(); showOpen(document.activeElement instanceof HTMLElement ? document.activeElement : openButton.current); }
      if (event.key.toLowerCase() === 'r') { event.preventDefault(); refresh(); }
    }
    document.addEventListener('keydown', shortcut);
    return () => document.removeEventListener('keydown', shortcut);
  }, []);

  async function probeEditor() {
    setOpening(true);
    setFeedback({ text: '正在加载编辑器', error: false });
    try {
      const { editor } = await loadMonaco();
      const model = editor.createModel('GitJun');
      try {
        const client = editor.createWebWorker({ worker: new EditorWorker() });
        try { await client.getProxy(); await client.withSyncedResources([model.uri]); }
        finally { client.dispose(); }
      } finally { model.dispose(); }
      setFeedback({ text: '编辑器已加载', error: false });
    } catch { setFeedback({ text: '编辑器加载失败，请重试', error: true }); }
    finally { setOpening(false); }
  }

  const wide = width >= 1200;
  const split = width >= 980;
  const nav = wide ? sizes[0] : 56;
  const listMax = Math.min(420, width - nav - 440 - (wide ? 16 : 8));
  const list = clamp(sizes[1], 240, listMax);
  function adjust(index: 0 | 1, value: number) {
    const next: Sizes = [...sizes];
    next[index] = clamp(value, ranges[index][0], index === 1 ? listMax : ranges[0][1]);
    setSizes(next); save(`gitjun.width.${page}`, next.join(','));
  }

  return <div className="shell">
    <header className="toolbar">
      <span className="brand"><GitBranch size={16} aria-hidden /> GitJun</span>
      <details ref={menu} className="menu">
        <summary ref={menuTrigger}>菜单</summary>
        <div className="menu-popover" aria-label="常用操作">
          <button onClick={() => { if (menu.current) menu.current.open = false; showOpen(menuTrigger.current); }}>打开仓库</button>
          <button onClick={() => { if (menu.current) menu.current.open = false; menuTrigger.current?.focus(); refresh(); }}>刷新</button>
          <button onClick={() => { if (menu.current) menu.current.open = false; menuTrigger.current?.focus(); select('设置'); }}>设置</button>
        </div>
      </details>
      <span className="muted toolbar-context">未打开仓库 · 无分支</span>
      <div className="toolbar-actions">
        <Button variant="outline" onClick={refresh} title="刷新" aria-label="刷新"><RefreshCw size={16} aria-hidden /></Button>
        {['Fetch', 'Pull', 'Push'].map(label => <Button key={label} variant="outline" disabled title="打开仓库并配置远程后可用">{label}</Button>)}
        <Button variant="outline" onClick={() => select('设置')} title="设置" aria-label="设置"><Settings size={16} aria-hidden /></Button>
      </div>
    </header>
    <div className="workspace" data-layout={wide ? 'wide' : split ? 'split' : 'compact'}>
      <nav id="navigation" aria-label="工作区导航" style={{ width: nav }}>
        {pages.map(([label, Icon]) => <button key={label} aria-current={page === label ? 'page' : undefined} aria-label={label} title={label} onClick={() => select(label)}>
          <Icon size={16} aria-hidden />{wide && <span>{label}</span>}
        </button>)}
      </nav>
      {wide && <Divider name="导航宽度" controls="navigation" value={nav} min={176} max={260} reset={() => adjust(0, defaults[0])} change={n => adjust(0, n)} />}
      <main aria-label={page}>
        <section id="panel-list" className="list-panel" aria-labelledby="list-title" hidden={!split && detail} style={split ? { width: list } : undefined}>
          <h1 id="list-title">{page}</h1>
          {page === '设置' ? <fieldset><legend>外观主题</legend>
            {([['system', '跟随系统'], ['light', '浅色'], ['dark', '深色']] as const).map(([value, label]) => <label key={value}>
              <input name="theme" type="radio" checked={theme === value} onChange={() => { setTheme(value); save('gitjun.theme', value); }} /> {label}
            </label>)}
          </fieldset> : <div className="card"><h2>尚未打开仓库</h2><p className="muted">仓库管理将在下一里程碑接入。</p>
            <Button ref={openButton} onClick={event => showOpen(event.currentTarget)}>打开仓库</Button>
            {page === '仓库' && <><Button variant="outline" disabled>初始化仓库</Button><p className="muted">没有最近记录</p></>}
          </div>}
          {!split && <Button ref={detailButton} variant="outline" onClick={() => setDetail(true)}>查看详情</Button>}
        </section>
        {split && <Divider name="中栏宽度" controls="panel-list" value={list} min={240} max={listMax} reset={() => adjust(1, defaults[1])} change={n => adjust(1, n)} />}
        <section className="detail-panel" aria-labelledby="detail-title" hidden={!split && !detail}>
          {!split && <Button variant="outline" onClick={() => { setDetail(false); requestAnimationFrame(() => detailButton.current?.focus()); }}><ArrowLeft size={16} aria-hidden />返回列表</Button>}
          <h2 ref={detailTitle} id="detail-title" tabIndex={-1}>{page}详情</h2>
          <div className="card"><h2>工程基础预览</h2><p className="muted">本地编辑器检测不访问仓库，也不会修改文件。</p>
            <Button disabled={opening} variant="outline" onClick={() => void probeEditor()}>加载编辑器</Button>
          </div>
        </section>
      </main>
    </div>
    <footer className="statusbar"><span>无分支</span><span className={feedback.error ? 'negative' : ''} aria-live="polite">{feedback.text}</span></footer>
    <dialog ref={dialog} aria-labelledby={dialogTitle} onClose={() => {
      const trigger = modalTrigger.current;
      if (trigger?.isConnected && trigger !== document.body) trigger.focus();
      else (openButton.current ?? menuTrigger.current)?.focus();
    }}>
      <h2 id={dialogTitle}>打开仓库</h2>
      <p>此版本仅提供工程基础。原生目录选择及仓库管理将在下一里程碑接入。</p>
      <form method="dialog"><Button type="submit" autoFocus>关闭</Button></form>
    </dialog>
  </div>;
}
