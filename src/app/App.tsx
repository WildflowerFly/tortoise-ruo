import { GitBranch } from 'lucide-react';
import { create } from 'zustand';
import { Button } from '@/components/ui/button';
import { EditorWorker, loadMonaco } from '@/components/editor/monaco';

const useShell = create<{ message: string }>(() => ({ message: 'GitJun' }));

export function App() {
  const message = useShell((s) => s.message);
  return <main className="flex min-h-dvh items-center justify-center gap-3"><GitBranch aria-hidden /> {message}<Button onClick={async () => {
    try {
      const { editor } = await loadMonaco();
      const model = editor.createModel('GitJun');
      try {
        const client = editor.createWebWorker({ worker: new EditorWorker() });
        try { await client.getProxy(); await client.withSyncedResources([model.uri]); }
        finally { client.dispose(); }
      } finally { model.dispose(); }
      useShell.setState({ message: '编辑器已加载' });
    } catch { useShell.setState({ message: '编辑器加载失败' }); }
  }}>加载编辑器</Button></main>;
}
