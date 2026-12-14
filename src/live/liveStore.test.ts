import { afterEach, beforeEach, expect, it } from 'vitest';
import { createFakeTransport } from '../transport/fake';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import type { LivePlayer } from '../transport/generated/LivePlayer';
import type { Request } from '../transport/generated/Request';
import type { Response } from '../transport/generated/Response';
import { TransportError } from '../transport/transport';
import {
  choosePlayer,
  hasLiveGame,
  liveRows,
  loadMoreHistory,
  loadOlderLive,
  refreshDelay,
  refreshLive,
  resetLiveStore,
  searchPlayers,
  useLiveStore,
} from './liveStore';

beforeEach(() => resetLiveStore());
afterEach(() => resetLiveStore());

const room = (id: string, over: Partial<LiveGame> = {}): LiveGame => ({
  id,
  event: 'Spring Cup',
  black: 'Lee Sedol',
  white: 'Park Junghwan',
  date: '2026-12-05',
  startTime: '19:00',
  moves: 0,
  status: 'upcoming',
  result: null,
  relayedBy: null,
  link: `https://home.yikeweiqi.com/#/live/${id}`,
  ...over,
});

const archived = (id: string): LiveHistoryGame => ({
  id,
  event: 'Historical Cup',
  date: '2008-12-16',
  black: 'Ke Jie',
  white: 'Hu Ranmin',
  blackRank: '9p',
  whiteRank: '5p',
  komi: 7.5,
  result: 'B+R',
});

const ke: LivePlayer = { name: 'Ke Jie', pid: '1195' };
const ids = (games: { id: string }[]) => games.map((g) => g.id);

function fake(pages: Record<number, LiveGame[]>, more = false) {
  const requests: Request[] = [];
  const transport = createFakeTransport((request): Response => {
    requests.push(request);
    if (request.type === 'liveList') {
      return { type: 'liveList', games: pages[request.page ?? 1] ?? [], more };
    }
    throw new Error(`unexpected ${request.type}`);
  });
  return { transport, requests };
}

it('auto refresh replaces page 1 and keeps older rows', async () => {
  useLiveStore.setState({
    firstPage: [room('a'), room('b')],
    older: [room('c')],
    page: 2,
    loaded: true,
  });
  const { transport } = fake({ 1: [room('d'), room('a')] });
  await refreshLive(transport, 'auto');
  expect(ids(liveRows(useLiveStore.getState()))).toEqual(['d', 'a', 'c']);
  expect(useLiveStore.getState().page).toBe(2);
});

it('a room missing from the new page 1 is dropped', async () => {
  useLiveStore.setState({ firstPage: [room('a'), room('b')], older: [], loaded: true });
  const { transport } = fake({ 1: [room('a')] });
  await refreshLive(transport, 'auto');
  expect(ids(liveRows(useLiveStore.getState()))).toEqual(['a']);
});

it('a room moved from an older page shows once', async () => {
  useLiveStore.setState({
    firstPage: [room('a')],
    older: [room('b'), room('c')],
    page: 2,
    loaded: true,
  });
  const { transport } = fake({ 1: [room('b'), room('a')] });
  await refreshLive(transport, 'auto');
  expect(ids(liveRows(useLiveStore.getState()))).toEqual(['b', 'a', 'c']);
});

it('manual refresh resets to page 1', async () => {
  useLiveStore.setState({ firstPage: [room('a')], older: [room('c')], page: 3, loaded: true });
  const { transport } = fake({ 1: [room('a')] });
  await refreshLive(transport, 'manual');
  const state = useLiveStore.getState();
  expect(state.older).toEqual([]);
  expect(state.page).toBe(1);
});

it('load older appends the next page without duplicates', async () => {
  useLiveStore.setState({ firstPage: [room('a'), room('b')], page: 1, more: true, loaded: true });
  const { transport, requests } = fake({ 2: [room('b'), room('c')] });
  await loadOlderLive(transport);
  const state = useLiveStore.getState();
  expect(requests).toEqual([{ type: 'liveList', page: 2 }]);
  expect(ids(state.older)).toEqual(['b', 'c']);
  expect(ids(liveRows(state))).toEqual(['a', 'b', 'c']);
  expect(state.page).toBe(2);
});

it('an auto failure keeps the rows and counts', async () => {
  useLiveStore.setState({ firstPage: [room('a')], loaded: true });
  let fail = true;
  const transport = createFakeTransport((request): Response => {
    if (request.type !== 'liveList') throw new Error('unexpected');
    if (fail) throw new TransportError('liveUnavailable', 'down');
    return { type: 'liveList', games: [room('a')], more: false };
  });
  await refreshLive(transport, 'auto');
  let state = useLiveStore.getState();
  expect(ids(state.firstPage)).toEqual(['a']);
  expect(state.listError).toBe('liveUnavailable');
  expect(state.failures).toBe(1);
  fail = false;
  await refreshLive(transport, 'auto');
  state = useLiveStore.getState();
  expect(state.failures).toBe(0);
  expect(state.listError).toBeNull();
});

it('a manual failure sets the error without counting', async () => {
  const transport = createFakeTransport((): Response => {
    throw new TransportError('liveUnavailable', 'down');
  });
  await refreshLive(transport, 'manual');
  const state = useLiveStore.getState();
  expect(state.listError).toBe('liveUnavailable');
  expect(state.failures).toBe(0);
});

it('refreshDelay doubles and caps', () => {
  expect(refreshDelay(0)).toBe(10_000);
  expect(refreshDelay(1)).toBe(20_000);
  expect(refreshDelay(3)).toBe(80_000);
  expect(refreshDelay(4)).toBe(120_000);
  expect(refreshDelay(9)).toBe(120_000);
});

it('hasLiveGame is false before any list and true with a live row', () => {
  expect(hasLiveGame(useLiveStore.getState())).toBe(false);
  useLiveStore.setState({ firstPage: [room('a', { status: 'live' })] });
  expect(hasLiveGame(useLiveStore.getState())).toBe(true);
});

it('a second refresh while one runs is skipped', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  const requests: Request[] = [];
  const transport = createFakeTransport(async (request): Promise<Response> => {
    requests.push(request);
    await gate;
    return { type: 'liveList', games: [], more: false };
  });
  const first = refreshLive(transport, 'auto');
  const second = refreshLive(transport, 'auto');
  release();
  await Promise.all([first, second]);
  expect(requests).toHaveLength(1);
});

function historyFake() {
  const requests: Request[] = [];
  const transport = createFakeTransport((request): Response => {
    requests.push(request);
    if (request.type === 'liveSearchPlayers') {
      return {
        type: 'livePlayers',
        players: request.name === 'Ke' ? [ke] : [ke, { name: 'Ke Xin', pid: '2' }],
      };
    }
    if (request.type === 'livePlayerGames') {
      return request.start === 0
        ? { type: 'liveHistory', total: 3, games: [archived('g1'), archived('g2')], more: true }
        : { type: 'liveHistory', total: 3, games: [archived('g2'), archived('g3')], more: false };
    }
    throw new Error(`unexpected ${request.type}`);
  });
  return { transport, requests };
}

it('a search with one hit chooses it and loads its games', async () => {
  const { transport } = historyFake();
  await searchPlayers(transport, 'Ke');
  const state = useLiveStore.getState();
  expect(state.searched).toBe(true);
  expect(state.player).toEqual(ke);
  expect(ids(state.history)).toEqual(['g1', 'g2']);
  expect(state.historyTotal).toBe(3);
  expect(state.historyMore).toBe(true);
  expect(state.searching).toBe(false);
});

it('a search with several hits waits for a choice, and choosing loads games', async () => {
  const { transport } = historyFake();
  await searchPlayers(transport, 'K');
  expect(useLiveStore.getState().players).toHaveLength(2);
  expect(useLiveStore.getState().player).toBeNull();
  await choosePlayer(transport, ke);
  const state = useLiveStore.getState();
  expect(state.player).toEqual(ke);
  expect(ids(state.history)).toEqual(['g1', 'g2']);
});

it('load more history asks from the games held and appends uniquely', async () => {
  const { transport, requests } = historyFake();
  await searchPlayers(transport, 'Ke');
  await loadMoreHistory(transport);
  expect(requests.at(-1)).toEqual({ type: 'livePlayerGames', pid: '1195', start: 2 });
  const state = useLiveStore.getState();
  expect(ids(state.history)).toEqual(['g1', 'g2', 'g3']);
  expect(state.historyMore).toBe(false);
});

it('a search failure lands in historyError', async () => {
  const transport = createFakeTransport((): Response => {
    throw new TransportError('liveUnavailable', 'down');
  });
  await searchPlayers(transport, 'Ke');
  const state = useLiveStore.getState();
  expect(state.historyError).toBe('liveUnavailable');
  expect(state.searching).toBe(false);
});

function gated() {
  const requests: Request[] = [];
  const gates: Array<{ page: number; release(games: LiveGame[]): void }> = [];
  const transport = createFakeTransport((request): Promise<Response> => {
    requests.push(request);
    if (request.type !== 'liveList') throw new Error('unexpected');
    return new Promise((resolve) =>
      gates.push({
        page: request.page ?? 1,
        release: (games) => resolve({ type: 'liveList', games, more: false }),
      }),
    );
  });
  return { transport, requests, gates };
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

it('a load older that races a manual refresh is discarded', async () => {
  useLiveStore.setState({
    firstPage: [room('a')],
    older: [room('b'), room('c')],
    page: 3,
    more: true,
    loaded: true,
  });
  const { transport, gates } = gated();
  const manual = refreshLive(transport, 'manual');
  const older = loadOlderLive(transport);
  gates[0].release([room('m')]);
  await manual;
  gates[1].release([room('p4')]);
  await older;
  const state = useLiveStore.getState();
  expect(gates[1].page).toBe(4);
  expect(state.page).toBe(1);
  expect(state.older).toEqual([]);
  expect(ids(liveRows(state))).toEqual(['m']);
  expect(state.olderBusy).toBe(false);
});

it('a manual refresh during an automatic one sends another request and wins', async () => {
  const { transport, requests, gates } = gated();
  const auto = refreshLive(transport, 'auto');
  const manual = refreshLive(transport, 'manual');
  expect(requests).toHaveLength(2);
  gates[1].release([room('manual')]);
  await manual;
  gates[0].release([room('auto')]);
  await auto;
  const state = useLiveStore.getState();
  expect(ids(state.firstPage)).toEqual(['manual']);
  expect(state.listBusy).toBe(false);
});

it('an automatic refresh during a manual one sends nothing', async () => {
  const { transport, requests, gates } = gated();
  const manual = refreshLive(transport, 'manual');
  await refreshLive(transport, 'auto');
  expect(requests).toHaveLength(1);
  gates[0].release([room('a')]);
  await manual;
  await flush();
  expect(useLiveStore.getState().listBusy).toBe(false);
});

it('manualBusy is set only while a manual refresh is in flight', async () => {
  const { transport, gates } = gated();
  const auto = refreshLive(transport, 'auto');
  expect(useLiveStore.getState().manualBusy).toBe(false);
  const manual = refreshLive(transport, 'manual');
  expect(useLiveStore.getState().manualBusy).toBe(true);
  gates[1].release([room('manual')]);
  await manual;
  expect(useLiveStore.getState().manualBusy).toBe(false);
  gates[0].release([room('auto')]);
  await auto;
  expect(useLiveStore.getState().manualBusy).toBe(false);
});

it('a superseded manual refresh does not clear manualBusy for the newer one', async () => {
  const { transport, gates } = gated();
  const first = refreshLive(transport, 'manual');
  const second = refreshLive(transport, 'manual');
  gates[0].release([room('first')]);
  await first;
  expect(useLiveStore.getState().manualBusy).toBe(true);
  gates[1].release([room('second')]);
  await second;
  expect(useLiveStore.getState().manualBusy).toBe(false);
  expect(ids(useLiveStore.getState().firstPage)).toEqual(['second']);
});

it('a failed manual refresh clears manualBusy', async () => {
  const transport = createFakeTransport((): Response => {
    throw new TransportError('liveUnavailable', 'down');
  });
  await refreshLive(transport, 'manual');
  expect(useLiveStore.getState().manualBusy).toBe(false);
});
