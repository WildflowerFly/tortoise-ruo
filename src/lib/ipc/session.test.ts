import { expect, it } from 'vitest';
import type { RepoSnapshot, TaskProgress } from './dto';
import { createRepoSession } from './session';

function snapshot(repoId: string, generation = 1): RepoSnapshot {
  return { repoId, generation, displayPath: '/test', worktree: '/test', gitDir: '/test/.git', commonDir: '/test/.git', head: { kind: 'unborn', reference: 'refs/heads/main' }, operation: { kind: 'idle', phase: null }, remotes: null };
}

it('ignores late selections and responses even after returning to the same repo', () => {
  const session = createRepoSession();
  const a = session.beginSelection();
  expect(session.acceptSelection(a, snapshot('a'))).toBe(true);
  const query = session.beginQuery()!;
  const b = session.beginSelection();
  expect(session.store.getState().snapshot).toBeNull();
  expect(session.acceptSelection(a, snapshot('a'))).toBe(false);
  expect(session.acceptSelection(b, snapshot('b'))).toBe(true);
  session.acceptSelection(session.beginSelection(), snapshot('a'));
  expect(session.acceptQuery(query, snapshot('a'))).toBe(false);
});

it('ignores old generations, overridden requests and out-of-order progress', () => {
  const session = createRepoSession();
  const epoch = session.beginSelection();
  session.acceptSelection(epoch, snapshot('repo'));
  const stale = session.beginQuery()!;
  expect(session.invalidate({ repoId: 'other', generation: 9, domains: ['status'] })).toBe(false);
  expect(session.invalidate({ repoId: 'repo', generation: 3, domains: ['status'] })).toBe(true);
  expect(session.acceptQuery(stale, snapshot('repo', 3))).toBe(false);
  const fresh = session.beginQuery()!;
  expect(session.acceptQuery(fresh, snapshot('repo', 2))).toBe(false);
  expect(session.acceptQuery(fresh, snapshot('repo', 3))).toBe(true);
  const key = { repoId: 'repo', taskId: 'operation' };
  const event: TaskProgress = { ...key, phase: 'succeeded', seq: 3, messageKey: 'operation.succeeded', progress: null, cancellable: false, error: null };
  expect(session.watchOperation(epoch, key)).toBe(true);
  expect(session.acceptProgress(event)).toBe(true);
  expect(session.acceptProgress({ ...event, seq: 2, phase: 'preparing' })).toBe(false);
  expect(session.acceptProgress({ ...event, seq: 4, repoId: 'other' })).toBe(false);
  expect(session.store.getState().progress).toEqual(event);
});
