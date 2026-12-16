import { act, render } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createFakeTransport } from '../transport/fake';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { Request } from '../transport/generated/Request';
import type { Response } from '../transport/generated/Response';
import { TransportError, type Transport } from '../transport/transport';
import { resetLiveStore, useLiveStore } from './liveStore';
import { useLiveRefresh } from './useLiveRefresh';

const room = (id: string): LiveGame => ({
  id,
  event: 'Spring Cup',
  black: 'Lee Sedol',
  white: 'Park Junghwan',
  date: '2026-12-05',
  startTime: '19:00',
  moves: 0,
  status: 'live',
  result: null,
  relayedBy: null,
  link: `https://home.yikeweiqi.com/#/live/${id}`,
});

function Probe({ transport, enabled = true }: { transport: Transport; enabled?: boolean }) {
  useLiveRefresh(transport, enabled);
  return null;
}

let visibility: DocumentVisibilityState;

beforeEach(() => {
  vi.useFakeTimers();
  visibility = 'visible';
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  resetLiveStore();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  resetLiveStore();
});

function counting(answer?: () => Response | Promise<Response>) {
  const requests: Request[] = [];
  const transport = createFakeTransport((request) => {
    requests.push(request);
    return answer ? answer() : { type: 'liveList', games: [room('a')], more: false };
  });
  return { transport, requests };
}

const advance = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

it('fetches once on mount and every 10 s', async () => {
  const { transport, requests } = counting();
  render(<Probe transport={transport} />);
  await advance(0);
  expect(requests).toHaveLength(1);
  await advance(10_000);
  expect(requests).toHaveLength(2);
  await advance(10_000);
  expect(requests).toHaveLength(3);
});

it('does not fetch while hidden, fetches once on becoming visible', async () => {
  const { transport, requests } = counting();
  render(<Probe transport={transport} />);
  await advance(0);
  visibility = 'hidden';
  act(() => void document.dispatchEvent(new Event('visibilitychange')));
  await advance(60_000);
  expect(requests).toHaveLength(1);
  visibility = 'visible';
  act(() => void document.dispatchEvent(new Event('visibilitychange')));
  await advance(0);
  expect(requests).toHaveLength(2);
  await advance(10_000);
  expect(requests).toHaveLength(3);
});

it('backs off after failures', async () => {
  let fail = 2;
  const { transport, requests } = counting(() => {
    if (fail-- > 0) throw new TransportError('liveUnavailable', 'down');
    return { type: 'liveList', games: [room('a')], more: false };
  });
  render(<Probe transport={transport} />);
  await advance(0);
  expect(requests).toHaveLength(1);
  await advance(19_999);
  expect(requests).toHaveLength(1);
  await advance(1);
  expect(requests).toHaveLength(2);
  await advance(39_999);
  expect(requests).toHaveLength(2);
  await advance(1);
  expect(requests).toHaveLength(3);
  await advance(10_000);
  expect(requests).toHaveLength(4);
});

it('stops after unmount', async () => {
  const { transport, requests } = counting();
  const view = render(<Probe transport={transport} />);
  await advance(0);
  view.unmount();
  await advance(60_000);
  expect(requests).toHaveLength(1);
});

it('a response after unmount still lands', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  const { transport } = counting(async () => {
    await gate;
    return { type: 'liveList', games: [room('a')], more: false };
  });
  const view = render(<Probe transport={transport} />);
  await advance(0);
  view.unmount();
  release();
  await advance(0);
  expect(useLiveStore.getState().firstPage.map((g) => g.id)).toEqual(['a']);
});

it('does nothing while disabled', async () => {
  const { transport, requests } = counting();
  const view = render(<Probe transport={transport} enabled={false} />);
  await advance(60_000);
  expect(requests).toHaveLength(0);
  view.rerender(<Probe transport={transport} enabled />);
  await advance(0);
  expect(requests).toHaveLength(1);
});

it('does not double fetch on remount when a list is in flight', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  const { transport, requests } = counting(async () => {
    await gate;
    return { type: 'liveList', games: [], more: false };
  });
  const view = render(<Probe transport={transport} />);
  await advance(0);
  view.unmount();
  render(<Probe transport={transport} />);
  await advance(0);
  expect(requests).toHaveLength(1);
  release();
  await advance(0);
});
