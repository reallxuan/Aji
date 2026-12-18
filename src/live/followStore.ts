import { create } from 'zustand';
import type { FollowState } from '../transport/generated/FollowState';

interface FollowStore {
  /** The game followed at its source, or the last state of a follow that ended; `null` none. */
  state: FollowState | null;
  apply(state: FollowState | null): void;
}

export const useFollowStore = create<FollowStore>()((set) => ({
  state: null,
  apply: (state) => set({ state }),
}));
