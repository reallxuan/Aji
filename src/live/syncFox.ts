import { create } from 'zustand';
import { syncFoxWindow, type ActionContext } from '../game/actions';
import { getSyncWindows } from '../transport/api';
import type { SyncWindow } from '../transport/generated/SyncWindow';

interface SyncFoxState {
  /** The windows to choose from, while the choice is open; `[]` says there is none. */
  windows: SyncWindow[] | null;
}

export const useSyncFoxStore = create<SyncFoxState>()(() => ({ windows: null }));

/**
 * "Sync Fox" (board sync design, section 7): one Fox game window starts at once; several open
 * the choice; none says what to open.
 */
export async function syncFox(ctx: ActionContext): Promise<void> {
  let windows: SyncWindow[];
  try {
    windows = await getSyncWindows(ctx.transport);
  } catch {
    windows = [];
  }
  if (windows.length === 1) {
    await syncFoxWindow(ctx, windows[0].id);
    return;
  }
  useSyncFoxStore.setState({ windows });
}
