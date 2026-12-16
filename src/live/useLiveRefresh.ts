import { useEffect } from 'react';
import type { Transport } from '../transport/transport';
import { refreshDelay, refreshLive, useLiveStore } from './liveStore';

/**
 * Keep the live list fresh while `enabled`: one fetch now and one every 10 seconds, backing off
 * after failures, paused while the window is hidden. It is a `setTimeout` chain, so a slow
 * request never overlaps the next one. With `enabled` false it holds no timer and no listener.
 */
export function useLiveRefresh(transport: Transport, enabled: boolean): void {
  useEffect(() => {
    if (!enabled) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;

    const clear = () => {
      if (timer !== undefined) clearTimeout(timer);
      timer = undefined;
    };
    const tick = async () => {
      clear();
      await refreshLive(transport, 'auto');
      if (stopped || document.visibilityState === 'hidden') return;
      clear();
      timer = setTimeout(() => void tick(), refreshDelay(useLiveStore.getState().failures));
    };
    const onVisibility = () => {
      if (document.visibilityState === 'hidden') clear();
      else void tick();
    };

    document.addEventListener('visibilitychange', onVisibility);
    if (document.visibilityState !== 'hidden') void tick();
    return () => {
      stopped = true;
      clear();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [transport, enabled]);
}
