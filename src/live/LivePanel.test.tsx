import { act, fireEvent, screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { resetGameStore, useGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import type { LivePlayer } from '../transport/generated/LivePlayer';
import type { Request } from '../transport/generated/Request';
import type { Response } from '../transport/generated/Response';
import { TransportError } from '../transport/transport';
import { LivePanel } from './LivePanel';
import { useFollowStore } from './followStore';
import { refreshLive, resetLiveStore, useLiveStore } from './liveStore';

afterEach(() => {
  resetGameStore();
  resetLiveStore();
  useFollowStore.setState({ state: null });
});

const room = (over: Partial<LiveGame> = {}): LiveGame => ({
  id: 'room-1',
  event: 'Spring Cup',
  black: 'Lee Sedol',
  white: 'Park Junghwan',
  date: '2026-12-05',
  startTime: '19:00',
  moves: 0,
  status: 'upcoming',
  result: null,
  relayedBy: null,
  link: 'https://home.yikeweiqi.com/#/live/room-1',
  ...over,
});

const archived = (over: Partial<LiveHistoryGame> = {}): LiveHistoryGame => ({
  id: 'game-1',
  event: 'Historical Cup',
  date: '2008-12-16',
  black: 'Ke Jie',
  white: 'Hu Ranmin',
  blackRank: '9p',
  whiteRank: '5p',
  komi: 7.5,
  result: 'B+R',
  ...over,
});

const player = (over: Partial<LivePlayer> = {}): LivePlayer => ({
  name: 'Ke Jie',
  pid: '1195',
  ...over,
});

type Answer = (request: Request) => Response | Promise<Response> | undefined;

function mount(answer: Answer) {
  return renderWithGame(<LivePanel />, {
    language: 'en',
    snapshot: makeSnapshot({ revision: 7, gameRevision: 5 }),
    answer,
  });
}

const list = (games: LiveGame[], more = false): Response => ({ type: 'liveList', games, more });
const ids = () =>
  screen
    .getAllByRole('listitem')
    .map((item) => item.querySelector('[data-live-game]')?.getAttribute('data-live-game'));

it('shows a loading line while the list runs', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  mount((request) => (request.type === 'liveList' ? gate.then(() => list([])) : undefined));
  expect(screen.getByText('Loading…')).toBeInTheDocument();
  await act(async () => {
    release();
    await gate;
  });
  expect(await screen.findByText('No live games right now.')).toBeInTheDocument();
});

it('groups rooms by status with counts', async () => {
  mount((request) =>
    request.type === 'liveList'
      ? list([
          room({ id: 'a', status: 'live' }),
          room({ id: 'b', status: 'upcoming' }),
          room({ id: 'c', status: 'finished', result: 'B+R' }),
          room({ id: 'd', status: 'live' }),
        ])
      : undefined,
  );
  await screen.findByRole('heading', { name: 'Live 2' });
  expect(screen.getAllByRole('heading').map((h) => h.textContent)).toEqual([
    'Live 2',
    'Upcoming 1',
    'Finished 1',
  ]);
  expect(ids()).toEqual(['a', 'd', 'b', 'c']);
});

it("shows each status's left and right columns", async () => {
  mount((request) =>
    request.type === 'liveList'
      ? list([
          room({ id: 'a', status: 'live', moves: 156, date: '2026-12-01' }),
          room({ id: 'b', status: 'upcoming', startTime: '19:00', date: '2026-12-05' }),
          room({ id: 'c', status: 'finished', date: '2026-11-30', result: 'W+3.5' }),
        ])
      : undefined,
  );
  await screen.findByText('Live now');
  expect(screen.getByText('156 moves')).toBeInTheDocument();
  expect(screen.getByText('19:00')).toBeInTheDocument();
  expect(screen.getByText('2026-12-05')).toBeInTheDocument();
  expect(screen.getByText('2026-11-30')).toBeInTheDocument();
  expect(screen.getByText('Result: W+3.5')).toBeInTheDocument();
  expect(screen.getAllByText('Lee Sedol vs Park Junghwan')).toHaveLength(3);
});

it("puts the relayer in the row's title", async () => {
  mount((request) =>
    request.type === 'liveList' ? list([room({ relayedBy: 'Kim' })]) : undefined,
  );
  const row = (await screen.findByText('Spring Cup')).closest('button')!;
  expect(row.getAttribute('title')).toContain('Kim');
});

it('highlights the room on the board', async () => {
  const opened = makeSnapshot({ revision: 8, gameRevision: 9 });
  mount((request) => {
    if (request.type === 'liveList') return list([room(), room({ id: 'room-2' })]);
    if (request.type === 'liveOpen') return { type: 'game', snapshot: opened, warnings: [] };
    return undefined;
  });
  const row = (await screen.findAllByText('Spring Cup'))[0].closest('button')!;
  expect(row).not.toHaveAttribute('aria-current');
  await act(async () => {
    fireEvent.click(row);
  });
  expect(row).toHaveAttribute('aria-current', 'true');
  expect(document.querySelectorAll('[aria-current]')).toHaveLength(1);
  act(() => useGameStore.getState().apply({ ...opened, revision: 12 }));
  expect(row).toHaveAttribute('aria-current', 'true');
  act(() => useGameStore.getState().apply({ ...opened, revision: 13, gameRevision: 10 }));
  expect(row).not.toHaveAttribute('aria-current');
});

it('opens the game through the guard', async () => {
  const opened = makeSnapshot({ revision: 8, gameRevision: 9 });
  const { requests } = mount((request) => {
    if (request.type === 'liveList') return list([room()]);
    if (request.type === 'liveOpen') return { type: 'game', snapshot: opened, warnings: [] };
    return undefined;
  });
  const row = (await screen.findByText('Spring Cup')).closest('button')!;
  await act(async () => {
    fireEvent.click(row);
  });
  expect(requests.filter((request) => request.type === 'liveOpen')).toEqual([
    {
      type: 'liveOpen',
      id: 'room-1',
      expectedRevision: 7,
      note: 'Yike live https://home.yikeweiqi.com/#/live/room-1',
    },
  ]);
});

it('keeps the side and the search across remounts', async () => {
  const answer: Answer = (request) => (request.type === 'liveList' ? list([]) : undefined);
  const first = mount(answer);
  await screen.findByText('No live games right now.');
  await act(async () => {
    fireEvent.click(screen.getByRole('tab', { name: 'Game archive' }));
  });
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke Jie' } });
  first.unmount();
  mount(answer);
  expect(screen.getByRole('tab', { name: 'Game archive' })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  expect(screen.getByLabelText('Player name')).toHaveValue('Ke Jie');
});

it('sends no list request on the history side', async () => {
  const { requests } = mount((request) => (request.type === 'liveList' ? list([]) : undefined));
  await screen.findByText('No live games right now.');
  await act(async () => {
    fireEvent.click(screen.getByRole('tab', { name: 'Game archive' }));
  });
  expect(screen.queryByRole('button', { name: 'Refresh' })).not.toBeInTheDocument();
  expect(requests.filter((request) => request.type === 'liveList')).toHaveLength(1);
});

it('shows a failed refresh above the kept rows', async () => {
  let attempts = 0;
  mount((request) => {
    if (request.type !== 'liveList') return undefined;
    attempts += 1;
    if (attempts === 1) return list([room()]);
    throw new TransportError('liveUnavailable', 'down');
  });
  await screen.findByText('Spring Cup');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
  });
  expect(await screen.findByText('Yike did not answer. Try again later.')).toBeInTheDocument();
  expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  expect(screen.getByText('Spring Cup')).toBeInTheDocument();
});

it('shows the error as an alert when there are no rows, and retries on Refresh', async () => {
  let attempts = 0;
  mount((request) => {
    if (request.type !== 'liveList') return undefined;
    attempts += 1;
    if (attempts === 1) throw new TransportError('liveUnavailable', 'down');
    return list([room()]);
  });
  expect(await screen.findByRole('alert')).toHaveTextContent(
    'Yike did not answer. Try again later.',
  );
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
  });
  expect(await screen.findByText('Spring Cup')).toBeInTheDocument();
  expect(screen.queryByRole('alert')).not.toBeInTheDocument();
});

it('Load older and Refresh call the store actions, one request each', async () => {
  const { requests } = mount((request) => {
    if (request.type !== 'liveList') return undefined;
    return (request.page ?? 1) === 1
      ? list([room()], true)
      : list([room(), room({ id: 'room-2', event: 'Older Cup' })]);
  });
  await screen.findByText('Spring Cup');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Load older' }));
  });
  expect(await screen.findByText('Older Cup')).toBeInTheDocument();
  expect(ids()).toEqual(['room-1', 'room-2']);
  expect(
    requests.filter((r) => r.type === 'liveList').map((r) => (r as { page?: number }).page ?? 1),
  ).toEqual([1, 2]);
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
  });
  expect(requests.filter((r) => r.type === 'liveList')).toHaveLength(3);
  expect(screen.queryByText('Older Cup')).not.toBeInTheDocument();
});

it('disables Refresh while a manual refresh runs and sends no second request', async () => {
  const gates: (() => void)[] = [];
  let calls = 0;
  const { requests } = mount((request) => {
    if (request.type !== 'liveList') return undefined;
    calls += 1;
    if (calls === 1) return list([room()]);
    return new Promise<Response>((resolve) => gates.push(() => resolve(list([room()]))));
  });
  await screen.findByText('Spring Cup');
  const button = screen.getByRole('button', { name: 'Refresh' });
  expect(button).toBeEnabled();
  await act(async () => {
    fireEvent.click(button);
  });
  expect(button).toBeDisabled();
  expect(button).toHaveAttribute('aria-busy', 'true');
  await act(async () => {
    fireEvent.click(button);
  });
  expect(requests.filter((r) => r.type === 'liveList')).toHaveLength(2);
  await act(async () => {
    gates[0]();
  });
  expect(button).toBeEnabled();
  expect(button).toHaveAttribute('aria-busy', 'false');
});

it('enables Refresh again when a manual refresh fails', async () => {
  let calls = 0;
  mount((request) => {
    if (request.type !== 'liveList') return undefined;
    calls += 1;
    if (calls === 1) return list([room()]);
    throw new TransportError('liveUnavailable', 'down');
  });
  await screen.findByText('Spring Cup');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
  });
  await screen.findByText('Yike did not answer. Try again later.');
  expect(screen.getByRole('button', { name: 'Refresh' })).toBeEnabled();
});

it('an automatic refresh in flight does not disable Refresh', async () => {
  let calls = 0;
  const { transport } = mount((request) => {
    if (request.type !== 'liveList') return undefined;
    calls += 1;
    return calls === 1 ? list([room()]) : new Promise<Response>(() => {});
  });
  await screen.findByText('Spring Cup');
  await act(async () => {
    void refreshLive(transport, 'auto');
  });
  expect(useLiveStore.getState().listBusy).toBe(true);
  expect(screen.getByRole('button', { name: 'Refresh' })).toBeEnabled();
});

async function toHistory() {
  await screen.findByText('No live games right now.');
  await act(async () => {
    fireEvent.click(screen.getByRole('tab', { name: 'Game archive' }));
  });
}

const historyAnswer =
  (players: LivePlayer[], opened?: ReturnType<typeof makeSnapshot>): Answer =>
  (request) => {
    if (request.type === 'liveList') return list([]);
    if (request.type === 'liveSearchPlayers') return { type: 'livePlayers', players };
    if (request.type === 'livePlayerGames')
      return { type: 'liveHistory', total: 2, games: [archived()], more: true };
    if (request.type === 'liveHistoryOpen' && opened)
      return { type: 'game', snapshot: opened, warnings: [] };
    return undefined;
  };

it('searches a player, lists their games and opens one, highlighted afterwards', async () => {
  const opened = makeSnapshot({ revision: 8, gameRevision: 9 });
  const { requests } = mount(
    historyAnswer([player(), player({ name: 'Ke Jie Jr', pid: '1200' })], opened),
  );
  await toHistory();
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke Jie' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  await act(async () => {
    fireEvent.click(await screen.findByText('Ke Jie'));
  });
  expect(requests).toContainEqual({ type: 'livePlayerGames', pid: '1195', start: 0 });
  const game = (await screen.findByText('Historical Cup')).closest('button')!;
  expect(screen.getByText('2 games')).toBeInTheDocument();
  expect(screen.getByText('Ke Jie (9p) vs Hu Ranmin (5p)')).toBeInTheDocument();
  await act(async () => {
    fireEvent.click(game);
  });
  expect(requests.filter((request) => request.type === 'liveHistoryOpen')).toEqual([
    { type: 'liveHistoryOpen', gid: 'game-1', expectedRevision: 7 },
  ]);
  expect(game).toHaveAttribute('aria-current', 'true');
  act(() => useGameStore.getState().apply({ ...opened, revision: 9, gameRevision: 10 }));
  expect(game).not.toHaveAttribute('aria-current');
});

it('opens a player directly when the search has one match, and loads the rest by itself', async () => {
  const { requests } = mount(historyAnswer([player()]));
  await toHistory();
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke Jie' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  expect(await screen.findByText('Historical Cup')).toBeInTheDocument();
  expect(requests).toContainEqual({ type: 'livePlayerGames', pid: '1195', start: 1 });
  expect(screen.queryByRole('button', { name: 'Load more games' })).not.toBeInTheDocument();
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Another player' }));
  });
  expect(screen.queryByText('Historical Cup')).not.toBeInTheDocument();
});

it('says so when the player search finds nobody', async () => {
  mount(historyAnswer([]));
  await toHistory();
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Nobody' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  expect(await screen.findByText('No player found.')).toBeInTheDocument();
});

it('shows a failed player search as an alert', async () => {
  mount((request) => {
    if (request.type === 'liveList') return list([]);
    if (request.type === 'liveSearchPlayers') throw new TransportError('liveUnavailable', 'down');
    return undefined;
  });
  await toHistory();
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  expect(await screen.findByRole('alert')).toHaveTextContent('Yike did not answer');
});

const spring = archived({
  id: 'a',
  event: 'Spring Cup',
  date: '2015-04-01',
  white: 'Park Junghwan',
});
const historical = archived({ id: 'b' });
const autumn = archived({ id: 'c', event: 'Autumn Cup', date: '2012-06-01', white: 'Shin Jinseo' });

/** One player, Ke Jie, whose archive is [spring, historical] then [autumn]; page 2 can be held. */
function archiveAnswer(second: 'hold' | 'fail' | 'answer' = 'answer') {
  let release: () => void = () => {};
  const answer: Answer = (request) => {
    if (request.type === 'liveList') return list([]);
    if (request.type === 'liveSearchPlayers') return { type: 'livePlayers', players: [player()] };
    if (request.type !== 'livePlayerGames') return undefined;
    if (request.start === 0)
      return { type: 'liveHistory', total: 3, games: [spring, historical], more: true };
    if (second === 'fail') throw new TransportError('liveUnavailable', 'down');
    const last: Response = { type: 'liveHistory', total: 3, games: [autumn], more: false };
    if (second === 'answer') return last;
    return new Promise<Response>((resolve) => {
      release = () => resolve(last);
    });
  };
  return { answer, release: () => release() };
}

async function searchKe() {
  await toHistory();
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke Jie' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  await screen.findByText('Spring Cup');
}

const shownEvents = () =>
  [...document.querySelectorAll('[data-live-history]')].map(
    (row) => row.querySelector('span span')!.textContent,
  );

it('shows the loading progress until the archive is complete', async () => {
  const archive = archiveAnswer('hold');
  mount(archive.answer);
  await searchKe();
  const bar = screen.getByRole('progressbar', { name: 'Loading 2 of 3' });
  expect(bar).toHaveAttribute('aria-valuenow', '2');
  expect(bar).toHaveAttribute('aria-valuemax', '3');
  await act(async () => archive.release());
  expect(await screen.findByText('Autumn Cup')).toBeInTheDocument();
  expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
});

it('filters by text and counts the matches, partial while loading', async () => {
  const archive = archiveAnswer('hold');
  mount(archive.answer);
  await searchKe();
  fireEvent.change(screen.getByLabelText('Competition or player'), { target: { value: 'spring' } });
  expect(shownEvents()).toEqual(['Spring Cup']);
  expect(screen.getByText('1 game matches (2 of 3 loaded)')).toBeInTheDocument();
  await act(async () => archive.release());
  expect(await screen.findByText('1 game matches')).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText('Competition or player'), { target: { value: 'shin' } });
  expect(shownEvents()).toEqual(['Autumn Cup']);
});

it('narrows by years listed from the archive, newest first', async () => {
  mount(archiveAnswer().answer);
  await searchKe();
  await screen.findByText('Autumn Cup');
  const from = screen.getByLabelText('From year');
  expect([...from.querySelectorAll('option')].map((o) => o.textContent)).toEqual([
    'All',
    '2015',
    '2012',
    '2008',
  ]);
  fireEvent.change(from, { target: { value: '2012' } });
  expect(shownEvents()).toEqual(['Spring Cup', 'Autumn Cup']);
  fireEvent.change(screen.getByLabelText('To year'), { target: { value: '2012' } });
  expect(shownEvents()).toEqual(['Autumn Cup']);
});

it('orders oldest first on request', async () => {
  mount(archiveAnswer().answer);
  await searchKe();
  await screen.findByText('Autumn Cup');
  expect(shownEvents()).toEqual(['Spring Cup', 'Autumn Cup', 'Historical Cup']);
  fireEvent.change(screen.getByLabelText('Order'), { target: { value: 'oldest' } });
  expect(shownEvents()).toEqual(['Historical Cup', 'Autumn Cup', 'Spring Cup']);
});

it('says so when nothing matches', async () => {
  mount(archiveAnswer().answer);
  await searchKe();
  fireEvent.change(screen.getByLabelText('Competition or player'), { target: { value: 'nobody' } });
  expect(screen.getByText('No games match.')).toBeInTheDocument();
  expect(shownEvents()).toEqual([]);
});

it('keeps the loaded games after a failed page, and retry asks for that page again', async () => {
  const { requests } = mount(archiveAnswer('fail').answer);
  await searchKe();
  expect(await screen.findByRole('alert')).toHaveTextContent('Yike did not answer');
  expect(shownEvents()).toEqual(['Spring Cup', 'Historical Cup']);
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  });
  const second = requests.filter(
    (request) => request.type === 'livePlayerGames' && request.start === 2,
  );
  expect(second).toHaveLength(2);
});

it('resets the text after another player is chosen and keeps the order', async () => {
  mount(archiveAnswer().answer);
  await searchKe();
  fireEvent.change(screen.getByLabelText('Competition or player'), { target: { value: 'spring' } });
  fireEvent.change(screen.getByLabelText('Order'), { target: { value: 'oldest' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Another player' }));
  });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  await screen.findByText('Spring Cup');
  expect(screen.getByLabelText('Competition or player')).toHaveValue('');
  expect(screen.getByLabelText('Order')).toHaveValue('oldest');
});

it('offers Retry when the loading pauses on an empty page, and counts the list as partial', async () => {
  const { requests } = mount((request) => {
    if (request.type === 'liveList') return list([]);
    if (request.type === 'liveSearchPlayers') return { type: 'livePlayers', players: [player()] };
    if (request.type !== 'livePlayerGames') return undefined;
    return request.start === 0
      ? { type: 'liveHistory', total: 3, games: [spring, historical], more: true }
      : { type: 'liveHistory', total: 3, games: [], more: true };
  });
  await searchKe();
  const retry = await screen.findByRole('button', { name: 'Retry' });
  fireEvent.change(screen.getByLabelText('Competition or player'), { target: { value: 'spring' } });
  expect(screen.getByText('1 game matches (2 of 3 loaded)')).toBeInTheDocument();
  await act(async () => {
    fireEvent.click(retry);
  });
  const second = requests.filter(
    (request) => request.type === 'livePlayerGames' && request.start === 2,
  );
  expect(second).toHaveLength(2);
});

it('marks the room being followed', async () => {
  useFollowStore.setState({
    state: {
      source: 'yike',
      room: 'a',
      link: 'https://home.yikeweiqi.com/#/live/room/a',
      status: 'live',
      moves: 156,
      result: null,
      lastFetchMs: null,
      nextFetchMs: null,
      error: null,
      waiting: 0,
      title: null,
    },
  });
  mount((request) =>
    request.type === 'liveList'
      ? list([
          room({ id: 'a', status: 'live', moves: 156 }),
          room({ id: 'b', status: 'live', moves: 40 }),
        ])
      : undefined,
  );
  await screen.findByText('Following');
  const row = (id: string) => document.querySelector(`[data-live-game="${id}"]`)!;
  expect(row('a')).toHaveAttribute('data-followed', 'true');
  expect(row('a')).toHaveTextContent('Following');
  expect(row('b')).not.toHaveAttribute('data-followed');
  expect(row('b')).toHaveTextContent('Live now');
});
