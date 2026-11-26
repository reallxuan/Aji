import { create } from 'zustand';

/** Whether 快捷键一览 shows (M4 shortcuts design 6.5, 6.6). */
export interface OverviewState {
  open: boolean;
  /** Opened by a held key, so its release hides it. */
  held: boolean;
  show(held: boolean): void;
  hide(): void;
  /** From a menu or a button: it stays until Esc, a click, or this again. */
  toggle(): void;
}

export const useOverviewStore = create<OverviewState>()((set, get) => ({
  open: false,
  held: false,
  show: (held) => set({ open: true, held }),
  hide: () => set({ open: false, held: false }),
  toggle: () => (get().open ? get().hide() : get().show(false)),
}));
