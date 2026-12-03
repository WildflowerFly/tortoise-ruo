import { useEffect, useRef, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import { ipc } from '@/lib/ipc/client';
import type { AppError, GitInstallation, GitSettings, RecentRepository, RepoSnapshot } from '@/lib/ipc/dto';

const messages: Record<string, string> = {
  'git.missing': '未检测到 Git，请安装 Git 或在设置指定可执行文件。',
  'git.pathInvalid': 'Git 路径无效，请输入可执行文件的绝对路径。',
  'git.versionUnsupported': 'Git 版本过低，最低需要 2.43.0。',
  'repo.invalid': '该目录不是有效的 Git 工作树，或目录不可访问。',
  'repo.directoryNotEmpty': '请选择不在已有仓库中的空目录。',
  'repo.branchNameInvalid': '默认初始分支名称不合法。',
  'repo.trustRequired': '请确认你信任所选目录。',
  'repo.pathUnsupported': '所选路径无法在此界面表示。',
  'preferences.unavailable': '无法保存应用设置，请检查应用数据目录。',
};
function diagnostic(error: unknown) {
  if (error && typeof error === 'object' && 'messageKey' in error) {
    return messages[(error as AppError).messageKey] ?? '操作失败，请检查当前仓库状态后重试。';
  }
  return '操作失败，请在桌面应用中重试。';
}

export function useRepositories(report: (text: string, error?: boolean) => void) {
  const native = isTauri();
  const [repo, setRepo] = useState<RepoSnapshot | null>(null);
  const [recent, setRecent] = useState<RecentRepository[]>([]);
  const [settings, setSettings] = useState<GitSettings | null>(null);
  const [version, setVersion] = useState<GitInstallation | null>(null);
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState('');
  const gate = useRef(false);

  useEffect(() => {
    if (!native) return;
    let active = true;
    void ipc.getSettings().then(value => { if (active) setSettings(value); }).catch(() => { if (active) setProblem('无法读取 Git 设置。'); });
    void ipc.recentRepositories().then(value => { if (active && !gate.current) setRecent(value); }).catch(() => undefined);
    void ipc.checkGit().then(value => { if (active && !gate.current) setVersion(value); }).catch(error => {
      if (active && !gate.current) report(diagnostic(error), true);
    });
    return () => { active = false; };
  }, [native, report]);

  async function run(action: () => Promise<void>) {
    if (!native) return false;
    if (gate.current) return false;
    gate.current = true;
    setPending(true); setProblem('');
    try { await action(); return true; }
    catch (error) { const text = diagnostic(error); setProblem(text); report(text, true); return false; }
    finally { gate.current = false; setPending(false); }
  }

  return {
    native, repo, recent, version, pending, problem, settings,
    clearProblem: () => setProblem(''),
    pick: (chosen: (path: string) => void) => run(async () => { const path = await ipc.pickDirectory(); if (path) chosen(path); }),
    open: (path: string, trusted: boolean, initialize: boolean) => run(async () => {
      const next = await (initialize ? ipc.createRepository : ipc.openRepository)({ path, trusted });
      if (repo && next.repoId !== repo.repoId) await ipc.closeRepository(repo.repoId).catch(() => undefined);
      setRepo(next);
      await ipc.recentRepositories().then(setRecent).catch(() => undefined);
      report(initialize ? '仓库已初始化' : '仓库已打开');
    }),
    close: () => run(async () => {
      if (!repo) return;
      await ipc.closeRepository(repo.repoId);
      setRepo(null); report('仓库已关闭');
    }),
    refresh: () => run(async () => {
      if (!repo) { report('当前没有已打开的仓库'); return; }
      const next = await ipc.repositoryStatus(repo.repoId);
      setRepo(next); report('仓库状态已刷新');
    }),
    remove: (path: string) => run(async () => {
      await ipc.removeRecent(path);
      setRecent(await ipc.recentRepositories()); report('已从最近记录移除');
    }),
    update: (value: GitSettings) => run(async () => {
      setSettings(await ipc.updateSettings(value));
      setVersion(null);
      await ipc.checkGit().then(setVersion).catch(() => undefined);
      report('Git 设置已保存');
    }),
  };
}
