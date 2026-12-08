import { create } from 'zustand';

/** Whether the live games panel is open, under the game title. The game menu opens it. */
export const useLivePanelStore = create<{ open: boolean; setOpen(open: boolean): void }>()(
  (set) => ({ open: false, setOpen: (open) => set({ open }) }),
);
