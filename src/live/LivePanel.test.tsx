import { act, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import type { LivePlayer } from '../transport/generated/LivePlayer';
import type { Request } from '../transport/generated/Request';
import type { Response } from '../transport/generated/Response';
import { TransportError } from '../transport/transport';
import { LivePanelContent } from './LivePanel';

afterEach(() => resetGameStore());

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

function mount(answer: (request: Request) => Response | Promise<Response> | undefined) {
  let closed = 0;
  const harness = renderWithGame(<LivePanelContent onDone={() => closed++} />, {
    language: 'en',
    snapshot: makeSnapshot({ revision: 7, gameRevision: 5 }),
    answer,
  });
  return { ...harness, closed: () => closed };
}

it('shows a loading line while the list runs', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  mount((request) =>
    request.type === 'liveList'
      ? gate.then(() => ({ type: 'liveList', games: [], more: false }))
      : undefined,
  );
  expect(screen.getByText('Loading…')).toBeInTheDocument();
  await act(async () => {
    release();
    await gate;
  });
  expect(await screen.findByText('No live games right now.')).toBeInTheDocument();
});

it('lists the games in the order the backend sent them', async () => {
  mount((request) =>
    request.type === 'liveList'
      ? {
          type: 'liveList',
          more: false,
          games: [
            room(),
            room({
              id: 'room-2',
              event: 'League',
              black: 'Cho Chikun',
              white: 'Iyama Yuta',
              date: '2026-12-04',
              startTime: '10:00',
              moves: 128,
              status: 'live',
              relayedBy: 'Yike',
            }),
            room({
              id: 'room-3',
              event: 'Final',
              black: 'Ke Jie',
              white: 'Shin Jinseo',
              date: '2026-12-03',
              startTime: '09:00',
              moves: 301,
              status: 'finished',
              result: 'B+R',
            }),
          ],
        }
      : undefined,
  );
  expect(await screen.findByText('Spring Cup')).toBeInTheDocument();
  const rows = screen
    .getAllByRole('listitem')
    .map((item) => item.querySelector('[data-live-game]')?.getAttribute('data-live-game'));
  expect(rows).toEqual(['room-1', 'room-2', 'room-3']);
  expect(screen.getByText('Upcoming')).toBeInTheDocument();
  const league = screen.getByText('League').closest('li')!;
  expect(within(league).getByText('Live')).toBeInTheDocument();
  expect(screen.getByText('Finished')).toBeInTheDocument();
  expect(screen.getByText('Lee Sedol vs Park Junghwan')).toBeInTheDocument();
  expect(screen.getByText('Starts 2026-12-05 at 19:00')).toBeInTheDocument();
  expect(screen.getByText('128 moves')).toBeInTheDocument();
  expect(screen.getByText('Result: B+R')).toBeInTheDocument();
  expect(screen.getByText('Relayed by Yike')).toBeInTheDocument();
  expect(screen.getByText('2026-12-04')).toBeInTheDocument();
});

it('loads older pages and appends them without duplicates', async () => {
  mount((request) => {
    if (request.type !== 'liveList') return undefined;
    if ((request.page ?? 1) === 1) {
      return { type: 'liveList', games: [room()], more: true };
    }
    return {
      type: 'liveList',
      games: [room(), room({ id: 'room-2', event: 'Older Cup' })],
      more: false,
    };
  });
  await screen.findByText('Spring Cup');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Load older' }));
  });
  expect(await screen.findByText('Older Cup')).toBeInTheDocument();
  const rows = screen
    .getAllByRole('listitem')
    .map((item) => item.querySelector('[data-live-game]')?.getAttribute('data-live-game'));
  expect(rows).toEqual(['room-1', 'room-2']);
  expect(screen.queryByRole('button', { name: 'Load older' })).not.toBeInTheDocument();
});

it('a row opens the game through the guard and closes the panel', async () => {
  const opened = makeSnapshot({ revision: 8, gameRevision: 5 });
  const { requests, closed } = mount((request) => {
    if (request.type === 'liveList') {
      return { type: 'liveList', games: [room()], more: false };
    }
    if (request.type === 'liveOpen') return { type: 'game', snapshot: opened, warnings: [] };
    return undefined;
  });
  const row = (await screen.findByText('Spring Cup')).closest('button');
  expect(row).not.toBeNull();
  await act(async () => {
    fireEvent.click(row!);
  });
  // The guard approved the session revision (7), as opening a file does; the reply is newer.
  expect(requests.filter((request) => request.type === 'liveOpen')).toEqual([
    { type: 'liveOpen', id: 'room-1', expectedRevision: 7 },
  ]);
  expect(closed()).toBe(1);
});

it('shows the error text when the list fails, and retries on Refresh', async () => {
  let attempts = 0;
  mount((request) => {
    if (request.type !== 'liveList') return undefined;
    attempts += 1;
    if (attempts === 1) throw new TransportError('liveUnavailable', 'down');
    return { type: 'liveList', games: [room()], more: false };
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

it('searches a player, lists their games and opens one', async () => {
  const opened = makeSnapshot({ revision: 8, gameRevision: 5 });
  const { requests, closed } = mount((request) => {
    if (request.type === 'liveList') {
      return { type: 'liveList', games: [], more: false };
    }
    if (request.type === 'liveSearchPlayers') {
      return {
        type: 'livePlayers',
        players: [player(), player({ name: 'Ke Jie Jr', pid: '1200' })],
      };
    }
    if (request.type === 'livePlayerGames') {
      return { type: 'liveHistory', total: 2, games: [archived()], more: true };
    }
    if (request.type === 'liveHistoryOpen') {
      return { type: 'game', snapshot: opened, warnings: [] };
    }
    return undefined;
  });
  await screen.findByText('No live games right now.');
  await act(async () => {
    fireEvent.click(screen.getByRole('tab', { name: 'Game archive' }));
  });
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke Jie' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  const first = await screen.findByText('Ke Jie');
  await act(async () => {
    fireEvent.click(first);
  });
  expect(requests).toContainEqual({ type: 'livePlayerGames', pid: '1195', start: 0 });
  const game = await screen.findByText('Historical Cup');
  expect(screen.getByText('2 games')).toBeInTheDocument();
  expect(screen.getByText('Ke Jie (9p) vs Hu Ranmin (5p)')).toBeInTheDocument();
  await act(async () => {
    fireEvent.click(game.closest('button')!);
  });
  expect(requests.filter((request) => request.type === 'liveHistoryOpen')).toEqual([
    { type: 'liveHistoryOpen', gid: 'game-1', expectedRevision: 7 },
  ]);
  expect(closed()).toBe(1);
});

it('opens a player directly when the search has one match', async () => {
  const { requests } = mount((request) => {
    if (request.type === 'liveList') {
      return { type: 'liveList', games: [], more: false };
    }
    if (request.type === 'liveSearchPlayers') {
      return { type: 'livePlayers', players: [player()] };
    }
    if (request.type === 'livePlayerGames') {
      return { type: 'liveHistory', total: 1, games: [archived()], more: false };
    }
    return undefined;
  });
  await screen.findByText('No live games right now.');
  await act(async () => {
    fireEvent.click(screen.getByRole('tab', { name: 'Game archive' }));
  });
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Ke Jie' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  expect(await screen.findByText('Historical Cup')).toBeInTheDocument();
  expect(requests).toContainEqual({ type: 'livePlayerGames', pid: '1195', start: 0 });
});

it('says so when the player search finds nobody', async () => {
  mount((request) => {
    if (request.type === 'liveList') {
      return { type: 'liveList', games: [], more: false };
    }
    if (request.type === 'liveSearchPlayers') {
      return { type: 'livePlayers', players: [] };
    }
    return undefined;
  });
  await screen.findByText('No live games right now.');
  await act(async () => {
    fireEvent.click(screen.getByRole('tab', { name: 'Game archive' }));
  });
  fireEvent.change(screen.getByLabelText('Player name'), { target: { value: 'Nobody' } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  });
  expect(await screen.findByText('No player found.')).toBeInTheDocument();
});
