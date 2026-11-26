import { create } from 'zustand';

/**
 * How to play the first candidate the main board shows (M4 shortcuts design 6.5): the board
 * publishes it while disc 1 shows, and `null` otherwise, so 下第一推荐点 never plays a hidden move.
 */
export interface PlayTopState {
  playTop: (() => void) | null;
  set(playTop: (() => void) | null): void;
}

export const usePlayTopStore = create<PlayTopState>()((set) => ({
  playTop: null,
  set: (playTop) => set({ playTop }),
}));
