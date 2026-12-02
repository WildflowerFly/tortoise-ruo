import { create } from 'zustand';
import type { RepoId, RepoInvalidated, RepoSnapshot, TaskKey, TaskProgress } from './dto';

type RequestStamp = { epoch: number; sequence: number; repoId: RepoId };
type Session = {
  epoch: number;
  sequence: number;
  generation: number;
  repoId: RepoId | null;
  snapshot: RepoSnapshot | null;
  operation: TaskKey | null;
  progress: TaskProgress | null;
};

export function createRepoSession() {
  const store = create<Session>(() => ({ epoch: 0, sequence: 0, generation: 0, repoId: null, snapshot: null, operation: null, progress: null }));
  const current = (stamp: RequestStamp) => {
    const { epoch, sequence, repoId } = store.getState();
    return epoch === stamp.epoch && sequence === stamp.sequence && repoId === stamp.repoId;
  };
  return {
    store,
    current,
    beginSelection() {
      const epoch = store.getState().epoch + 1;
      store.setState({ epoch, sequence: 0, generation: 0, repoId: null, snapshot: null, operation: null, progress: null });
      return epoch;
    },
    acceptSelection(epoch: number, snapshot: RepoSnapshot) {
      if (store.getState().epoch !== epoch) return false;
      store.setState({ repoId: snapshot.repoId, snapshot, generation: snapshot.generation });
      return true;
    },
    beginQuery(): RequestStamp | null {
      const { epoch, sequence, repoId } = store.getState();
      if (!repoId) return null;
      store.setState({ sequence: sequence + 1 });
      return { epoch, sequence: sequence + 1, repoId };
    },
    acceptQuery(stamp: RequestStamp, snapshot: RepoSnapshot) {
      if (!current(stamp) || snapshot.repoId !== stamp.repoId || snapshot.generation < store.getState().generation) return false;
      store.setState({ snapshot, generation: snapshot.generation });
      return true;
    },
    invalidate({ repoId, generation }: RepoInvalidated) {
      const current = store.getState();
      if (current.repoId !== repoId || generation <= current.generation) return false;
      store.setState({ generation, sequence: current.sequence + 1 });
      return true;
    },
    watchOperation(epoch: number, operation: TaskKey) {
      const current = store.getState();
      if (epoch !== current.epoch || operation.repoId !== current.repoId) return false;
      store.setState({ operation, progress: null });
      return true;
    },
    acceptProgress(update: TaskProgress) {
      const { operation, progress, repoId } = store.getState();
      if (update.repoId !== repoId || update.taskId !== operation?.taskId || (progress && update.seq <= progress.seq)) return false;
      store.setState({ progress: update });
      return true;
    },
  };
}

export const repoSession = createRepoSession();
