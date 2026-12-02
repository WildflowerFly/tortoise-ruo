import { StrictMode, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { App } from './app/App';
import './style.css';

function Root() {
  useEffect(() => {
    if (isTauri()) void invoke('shell_ready').catch(console.error);
  }, []);
  return <App />;
}

createRoot(document.getElementById('root')!).render(<StrictMode><Root /></StrictMode>);
