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
  leavePlayer,
  loadOlderLive,
  refreshDelay,
  refreshLive,
  resetLiveStore,
  retryArchive,
  searchPlayers,
  setArchiveFilter,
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

type Page = { total: number; games: LiveHistoryGame[]; more: boolean };
type Pages = Record<string, Record<number, Page | Error>>;

/** Answers `livePlayerGames` from `pages[pid][start]`; a missing page waits until released. */
function historyFake(pages: Pages, players: LivePlayer[] = [ke]) {
  const requests: Request[] = [];
  const waiting: Array<{ pid: string; start: number; release(): void }> = [];
  const answer = (pid: string, start: number): Response => {
    const page = pages[pid]?.[start];
    if (page instanceof Error) throw page;
    if (!page) throw new Error(`no page ${pid}@${start}`);
    return { type: 'liveHistory', ...page };
  };
  const transport = createFakeTransport((request): Response | Promise<Response> => {
    requests.push(request);
    if (request.type === 'liveSearchPlayers') return { type: 'livePlayers', players };
    if (request.type === 'livePlayerGames') {
      const { pid, start } = request;
      if (pages[pid]?.[start] !== undefined) return answer(pid, start);
      return new Promise<Response>((resolve, reject) => {
        waiting.push({
          pid,
          start,
          release: () => {
            try {
              resolve(answer(pid, start));
            } catch (failure) {
              reject(failure);
            }
          },
        });
      });
    }
    throw new Error(`unexpected ${request.type}`);
  });
  const starts = () =>
    requests.flatMap((r) => (r.type === 'livePlayerGames' ? [`${r.pid}@${r.start}`] : []));
  return { transport, requests, waiting, starts };
}

const page = (total: number, more: boolean, ...gameIds: string[]): Page => ({
  total,
  more,
  games: gameIds.map(archived),
});
const lee: LivePlayer = { name: 'Lee Sedol', pid: '7' };

it('a search with one hit chooses it and loads the whole archive', async () => {
  const { transport, starts } = historyFake({
    '1195': { 0: page(5, true, 'g1', 'g2'), 2: page(5, true, 'g3', 'g4'), 4: page(5, false, 'g5') },
  });
  await searchPlayers(transport, 'Ke');
  const state = useLiveStore.getState();
  expect(state.player).toEqual(ke);
  expect(starts()).toEqual(['1195@0', '1195@2', '1195@4']);
  expect(ids(state.history)).toEqual(['g1', 'g2', 'g3', 'g4', 'g5']);
  expect(state.historyTotal).toBe(5);
  expect(state.historyComplete).toBe(true);
  expect(state.historyBusy).toBe(false);
  expect(state.searching).toBe(false);
});

it('a search with several hits waits for a choice, and choosing loads games', async () => {
  const { transport } = historyFake({ '1195': { 0: page(2, false, 'g1', 'g2') } }, [ke, lee]);
  await searchPlayers(transport, 'K');
  expect(useLiveStore.getState().players).toHaveLength(2);
  expect(useLiveStore.getState().player).toBeNull();
  await choosePlayer(transport, ke);
  expect(ids(useLiveStore.getState().history)).toEqual(['g1', 'g2']);
});

it('a page with no rows pauses the loading, and choosing the player again resumes it', async () => {
  const pages: Pages = { '1195': { 0: page(9, true, 'g1', 'g2'), 2: page(9, true) } };
  const { transport, starts } = historyFake(pages);
  await choosePlayer(transport, ke);
  expect(starts()).toEqual(['1195@0', '1195@2']);
  let state = useLiveStore.getState();
  expect(state.historyComplete).toBe(false);
  expect(state.historyBusy).toBe(false);

  pages['1195'][2] = page(3, false, 'g3');
  await choosePlayer(transport, ke);
  state = useLiveStore.getState();
  expect(starts()).toEqual(['1195@0', '1195@2', '1195@2']);
  expect(ids(state.history)).toEqual(['g1', 'g2', 'g3']);
  expect(state.historyComplete).toBe(true);
});

it('a page that adds no new game pauses the loading, and retry asks for the next page', async () => {
  const pages: Pages = {
    '1195': { 0: page(9, true, 'g1', 'g2'), 2: page(9, true, 'g1', 'g2') },
  };
  const { transport, starts } = historyFake(pages);
  await choosePlayer(transport, ke);
  expect(starts()).toEqual(['1195@0', '1195@2']);
  expect(ids(useLiveStore.getState().history)).toEqual(['g1', 'g2']);
  expect(useLiveStore.getState().historyComplete).toBe(false);

  pages['1195'][4] = page(9, false, 'g3');
  await retryArchive(transport);
  expect(starts()).toEqual(['1195@0', '1195@2', '1195@4']);
  expect(ids(useLiveStore.getState().history)).toEqual(['g1', 'g2', 'g3']);
});

it('a new search during a long archive load stays searching until its own answer', async () => {
  const requests: Request[] = [];
  let releaseArchive: () => void = () => {};
  let releaseSearch: () => void = () => {};
  const transport = createFakeTransport((request): Response | Promise<Response> => {
    requests.push(request);
    if (request.type === 'liveSearchPlayers') {
      if (request.name === 'Ke') return { type: 'livePlayers', players: [ke] };
      return new Promise((resolve) => {
        releaseSearch = () => resolve({ type: 'livePlayers', players: [lee, ke] });
      });
    }
    if (request.type === 'livePlayerGames') {
      if (request.start === 0) return { type: 'liveHistory', ...page(3, true, 'k1', 'k2') };
      return new Promise((resolve) => {
        releaseArchive = () => resolve({ type: 'liveHistory', ...page(3, false, 'k3') });
      });
    }
    throw new Error(`unexpected ${request.type}`);
  });
  const first = searchPlayers(transport, 'Ke');
  await flush();
  const second = searchPlayers(transport, 'Lee');
  await flush();
  releaseArchive();
  await first;
  let state = useLiveStore.getState();
  expect(state.searching).toBe(true);
  expect(state.player).toBeNull();
  expect(state.history).toEqual([]);

  releaseSearch();
  await second;
  state = useLiveStore.getState();
  expect(state.searching).toBe(false);
  expect(state.players).toEqual([lee, ke]);
  expect(state.player).toBeNull();
});

it('the next offset adds the rows a page returned, duplicates included', async () => {
  const { transport, starts } = historyFake({
    '1195': {
      0: page(5, true, 'g1', 'g2'),
      2: page(5, true, 'g2', 'g3'),
      4: page(5, false, 'g4'),
    },
  });
  await choosePlayer(transport, ke);
  expect(starts()).toEqual(['1195@0', '1195@2', '1195@4']);
  expect(ids(useLiveStore.getState().history)).toEqual(['g1', 'g2', 'g3', 'g4']);
});

it('leaving a player mid-load keeps its late answer out of the shown list and resumes later', async () => {
  const pages: Pages = {
    '1195': { 0: page(4, true, 'k1', 'k2') },
    '7': { 0: page(1, false, 'l1') },
  };
  const { transport, waiting, starts } = historyFake(pages);
  const first = choosePlayer(transport, ke);
  await flush();
  expect(waiting.map((w) => `${w.pid}@${w.start}`)).toEqual(['1195@2']);
  await choosePlayer(transport, lee);
  pages['1195'][2] = page(4, false, 'k3', 'k4');
  waiting[0].release();
  await first;
  expect(ids(useLiveStore.getState().history)).toEqual(['l1']);
  expect(useLiveStore.getState().player).toEqual(lee);

  await choosePlayer(transport, ke);
  expect(starts()).toEqual(['1195@0', '1195@2', '7@0']);
  expect(ids(useLiveStore.getState().history)).toEqual(['k1', 'k2', 'k3', 'k4']);
  expect(useLiveStore.getState().historyComplete).toBe(true);
});

it('coming back while the old request is still out neither skips nor repeats a page', async () => {
  const pages: Pages = {
    '1195': { 0: page(6, true, 'k1', 'k2') },
    '7': { 0: page(1, false, 'l1') },
  };
  const { transport, waiting } = historyFake(pages);
  const first = choosePlayer(transport, ke);
  await flush();
  await choosePlayer(transport, lee);
  const second = choosePlayer(transport, ke);
  await flush();
  expect(waiting.map((w) => `${w.pid}@${w.start}`)).toEqual(['1195@2', '1195@2']);
  pages['1195'][2] = page(6, true, 'k3', 'k4');
  pages['1195'][4] = page(6, false, 'k5', 'k6');
  waiting[0].release();
  waiting[1].release();
  await Promise.all([first, second]);
  expect(ids(useLiveStore.getState().history)).toEqual(['k1', 'k2', 'k3', 'k4', 'k5', 'k6']);
  expect(useLiveStore.getState().historyComplete).toBe(true);
});

it('going back to a complete player sends nothing', async () => {
  const { transport, requests } = historyFake({
    '1195': { 0: page(1, false, 'k1') },
    '7': { 0: page(1, false, 'l1') },
  });
  await choosePlayer(transport, ke);
  await choosePlayer(transport, lee);
  const sent = requests.length;
  await choosePlayer(transport, ke);
  expect(requests).toHaveLength(sent);
  expect(ids(useLiveStore.getState().history)).toEqual(['k1']);
});

it('a failed page keeps the rows, and retry resumes at that page', async () => {
  const pages: Pages = {
    '1195': {
      0: page(3, true, 'k1', 'k2'),
      2: new TransportError('liveUnavailable', 'down'),
    },
  };
  const { transport, starts } = historyFake(pages);
  await choosePlayer(transport, ke);
  let state = useLiveStore.getState();
  expect(ids(state.history)).toEqual(['k1', 'k2']);
  expect(state.historyError).toBe('liveUnavailable');
  expect(state.historyBusy).toBe(false);
  expect(state.historyComplete).toBe(false);

  pages['1195'][2] = page(3, false, 'k3');
  await retryArchive(transport);
  state = useLiveStore.getState();
  expect(starts()).toEqual(['1195@0', '1195@2', '1195@2']);
  expect(state.historyError).toBeNull();
  expect(ids(state.history)).toEqual(['k1', 'k2', 'k3']);
});

it('choosing a player resets the text and years and keeps the order', async () => {
  const { transport } = historyFake({ '1195': { 0: page(1, false, 'k1') } });
  setArchiveFilter({ text: 'Cup', from: 2010, to: 2012, order: 'oldest' });
  await choosePlayer(transport, ke);
  expect(useLiveStore.getState().archiveFilter).toEqual({
    text: '',
    from: null,
    to: null,
    order: 'oldest',
  });
});

it('leaving a player clears it, and a late answer changes nothing shown', async () => {
  const pages: Pages = { '1195': { 0: page(4, true, 'k1', 'k2') } };
  const { transport, waiting } = historyFake(pages);
  const loading = choosePlayer(transport, ke);
  await flush();
  leavePlayer();
  pages['1195'][2] = page(4, false, 'k3', 'k4');
  waiting[0].release();
  await loading;
  const state = useLiveStore.getState();
  expect(state.player).toBeNull();
  expect(state.history).toEqual([]);
  expect(state.historyBusy).toBe(false);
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
