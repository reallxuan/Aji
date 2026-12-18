import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, expect, it } from 'vitest';
import { createFakeTransport } from '../transport/fake';
import type { FollowState } from '../transport/generated/FollowState';
import type { Request } from '../transport/generated/Request';
import { TransportProvider } from '../transport/TransportProvider';
import { useFollowStore } from './followStore';
import { useFollowSync } from './useFollowSync';

const state: FollowState = {
  source: 'yike',
  room: '7',
  link: 'https://home.yikeweiqi.com/#/live/room/7',
  status: 'live',
  moves: 3,
  result: null,
  lastFetchMs: null,
  nextFetchMs: null,
  error: null,
  waiting: 0,
  title: null,
};

afterEach(() => useFollowStore.setState({ state: null }));

function setup() {
  const requests: Request[] = [];
  const transport = createFakeTransport((request) => {
    requests.push(request);
    if (request.type === 'followState') return { type: 'followState', state };
    return { type: 'ok' };
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <TransportProvider transport={transport}>{children}</TransportProvider>
  );
  renderHook(() => useFollowSync(), { wrapper });
  return { transport, requests };
}

function setVisibility(value: 'visible' | 'hidden') {
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => value });
  document.dispatchEvent(new Event('visibilitychange'));
}

it('loads the state, then follows the event', async () => {
  const { transport } = setup();
  await act(async () => {});
  expect(useFollowStore.getState().state).toEqual(state);
  act(() => transport.emit({ type: 'followState', state: null }));
  expect(useFollowStore.getState().state).toBeNull();
});

it('tells the backend when the window hides and shows', async () => {
  const { requests } = setup();
  await act(async () => {});
  await act(async () => setVisibility('hidden'));
  await act(async () => setVisibility('visible'));
  const sent = requests.filter((r) => r.type === 'followVisible');
  expect(sent).toEqual([
    { type: 'followVisible', visible: false },
    { type: 'followVisible', visible: true },
  ]);
});
