import { act, fireEvent, screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import type { LiveGame } from '../transport/generated/LiveGame';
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
    request.type === 'liveList' ? gate.then(() => ({ type: 'liveList', games: [] })) : undefined,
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
  expect(screen.getByText('Live')).toBeInTheDocument();
  expect(screen.getByText('Finished')).toBeInTheDocument();
  expect(screen.getByText('Lee Sedol vs Park Junghwan')).toBeInTheDocument();
  expect(screen.getByText('Starts 2026-12-05 at 19:00')).toBeInTheDocument();
  expect(screen.getByText('128 moves')).toBeInTheDocument();
  expect(screen.getByText('Result: B+R')).toBeInTheDocument();
  expect(screen.getByText('Relayed by Yike')).toBeInTheDocument();
});

it('a row opens the game through the guard and closes the panel', async () => {
  const opened = makeSnapshot({ revision: 8, gameRevision: 5 });
  const { requests, closed } = mount((request) => {
    if (request.type === 'liveList') return { type: 'liveList', games: [room()] };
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
    return { type: 'liveList', games: [room()] };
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
