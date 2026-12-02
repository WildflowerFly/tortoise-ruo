import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';

export { EditorWorker };

// M0 uses the core worker for plain text. Register language workers alongside their providers.
export async function loadMonaco() {
  globalThis.MonacoEnvironment = { getWorker: () => new EditorWorker() };
  return import('monaco-editor');
}
