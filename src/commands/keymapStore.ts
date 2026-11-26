import { create } from 'zustand';

/** The shortcut editor's state the dispatcher needs (M4 shortcuts design 6.3). */
export interface KeymapState {
  /** While the editor records a chord, no key or button runs a command. */
  recording: boolean;
  setRecording(on: boolean): void;
}

export const useKeymapStore = create<KeymapState>()((set) => ({
  recording: false,
  setRecording: (recording) => set({ recording }),
}));
