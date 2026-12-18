import { useEffect } from 'react';
import { followVisible, getFollowState } from '../transport/api';
import { useTransport } from '../transport/TransportProvider';
import { useFollowStore } from './followStore';

/**
 * Keeps `useFollowStore` on the backend's follow: the state now, then every `followState`
 * event. It also tells the backend when the window hides and shows, which sets how often the
 * source is fetched. The interface itself fetches nothing (charter 6.1).
 */
export function useFollowSync(): void {
  const transport = useTransport();
  useEffect(() => {
    let active = true;
    const unsubscribe = transport.subscribe((event) => {
      if (active && event.type === 'followState') useFollowStore.getState().apply(event.state);
    });
    getFollowState(transport).then(
      (state) => {
        if (active) useFollowStore.getState().apply(state);
      },
      () => {
        // The next event fills it in.
      },
    );
    const onVisibility = () => {
      void followVisible(transport, document.visibilityState !== 'hidden').catch(() => undefined);
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      active = false;
      unsubscribe();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [transport]);
}
