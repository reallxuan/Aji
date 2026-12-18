import { act, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import { useFollowStore } from '../live/followStore';
import type { FollowState } from '../transport/generated/FollowState';
import { FollowLine } from './FollowLine';

const NOW = 1_800_000_000_000;

function follow(over: Partial<FollowState> = {}): FollowState {
  return {
    source: 'yike',
    room: '1',
    link: 'https://home.yikeweiqi.com/#/live/room/1',
    status: 'live',
    moves: 87,
    result: null,
    lastFetchMs: NOW - 2000,
    nextFetchMs: NOW + 3000,
    error: null,
    waiting: 0,
    title: null,
    ...over,
  };
}

beforeEach(() => {
  vi.useFakeTimers({ now: NOW, toFake: ['Date', 'setInterval', 'clearInterval'] });
  resetGameStore();
});
afterEach(() => {
  vi.useRealTimers();
  useFollowStore.setState({ state: null });
});

const line = () => document.querySelector('[data-follow-line]');
const atTip = makeSnapshot({ node: 87, sourceTip: 87 });
const away = makeSnapshot({ node: 40, sourceTip: 90, unseen: 3 });

it('shows nothing without a follow', () => {
  renderWithGame(<FollowLine />);
  expect(line()).toBeNull();
});

it.each([
  ['zh-CN', follow(), atTip, ['直播中', '第 87 手，2 秒前更新']],
  ['en', follow(), atTip, ['Live', 'Move 87, updated 2 s ago']],
  ['zh-CN', follow({ moves: 90 }), away, ['直播中', '3 手新棋', '到最新一手']],
  ['en', follow({ moves: 90 }), away, ['Live', '3 new moves', 'Go to last move']],
  [
    'zh-CN',
    follow({ status: 'upcoming', moves: 0, nextFetchMs: NOW + 30000 }),
    atTip,
    ['未开始', '等待第一手，30 秒后刷新'],
  ],
  [
    'en',
    follow({ status: 'upcoming', moves: 0, nextFetchMs: NOW + 30000 }),
    atTip,
    ['Upcoming', 'Waiting for the first move, next check in 30 s'],
  ],
  [
    'zh-CN',
    follow({ status: 'failing', error: 'liveUnavailable', nextFetchMs: NOW + 30000 }),
    atTip,
    ['连接失败', '30 秒后重试'],
  ],
  [
    'en',
    follow({ status: 'failing', error: 'liveUnavailable', nextFetchMs: NOW + 30000 }),
    atTip,
    ['Connection failed', 'retrying in 30 s'],
  ],
  [
    'zh-CN',
    follow({ status: 'finished', moves: 211, result: '白中盘胜', nextFetchMs: null }),
    atTip,
    ['已结束', '白中盘胜，共 211 手', '关闭'],
  ],
  [
    'en',
    follow({ status: 'finished', moves: 211, result: 'W+R', nextFetchMs: null }),
    atTip,
    ['Finished', 'W+R, 211 moves', 'Close'],
  ],
  [
    'zh-CN',
    follow({ status: 'otherGame', nextFetchMs: null }),
    atTip,
    ['已停止跟随', '来源换了一盘棋'],
  ],
  [
    'en',
    follow({ status: 'otherGame', nextFetchMs: null }),
    atTip,
    ['Following stopped', 'The source moved to another game'],
  ],
] as const)('%s %o shows its state', (language, state, snapshot, texts) => {
  useFollowStore.setState({ state });
  renderWithGame(<FollowLine />, { language, snapshot });
  for (const text of texts) expect(line()).toHaveTextContent(text);
  expect(line()!.textContent).not.toContain('·');
});

it('shows the unseen count only when moves are unseen', () => {
  useFollowStore.setState({ state: follow() });
  renderWithGame(<FollowLine />, { snapshot: atTip });
  expect(document.querySelector('[data-follow-unseen]')).toBeNull();
  expect(screen.queryByRole('button', { name: '到最新一手' })).toBeNull();
});

it('goes to the last move and stops', async () => {
  useFollowStore.setState({ state: follow({ moves: 90 }) });
  const { requests } = renderWithGame(<FollowLine />, {
    snapshot: away,
    answer: (request) => (request.type === 'followStop' ? { type: 'ok' } : undefined),
  });
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '到最新一手' })));
  expect(requests).toContainEqual({ type: 'gameNavigate', to: { node: 90 } });
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '停止跟随' })));
  expect(requests).toContainEqual({ type: 'followStop' });
});

it('closes the line of a finished game', async () => {
  useFollowStore.setState({ state: follow({ status: 'finished', nextFetchMs: null }) });
  const { requests } = renderWithGame(<FollowLine />, {
    snapshot: atTip,
    answer: (request) => (request.type === 'followStop' ? { type: 'ok' } : undefined),
  });
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '关闭' })));
  expect(requests).toContainEqual({ type: 'followStop' });
  expect(line()).toBeNull();
});

it('counts the time since the last update', () => {
  useFollowStore.setState({ state: follow() });
  renderWithGame(<FollowLine />, { snapshot: atTip });
  act(() => void vi.advanceTimersByTime(3000));
  expect(line()).toHaveTextContent('5 秒前更新');
});

const fox = (over: Partial<FollowState> = {}) =>
  follow({ source: 'fox', room: '45851号', link: '', nextFetchMs: null, ...over });

it.each([
  ['zh-CN', fox(), ['同步野狐', '第 87 手', '停止同步']],
  ['en', fox(), ['Syncing Fox', 'Move 87', 'Stop']],
  [
    'zh-CN',
    fox({ status: 'minimised', waiting: 3 }),
    ['野狐已最小化', '3 手待同步', '后台继续同步', '总是'],
  ],
  [
    'en',
    fox({ status: 'minimised', waiting: 3 }),
    ['Fox minimised', '3 moves waiting', 'Keep syncing in the background', 'Always'],
  ],
  ['zh-CN', fox({ status: 'unreadable' }), ['看不清棋盘', '停在第 87 手']],
  ['en', fox({ status: 'unreadable' }), ['Cannot read the board', 'Last good move 87']],
  ['zh-CN', fox({ status: 'newGame' }), ['野狐换了一盘棋', '当前对局已保留', '打开新对局']],
  ['en', fox({ status: 'newGame' }), ['Another game in Fox', 'This game is kept', 'Open it']],
] as const)('%s Fox line %o', (language, state, texts) => {
  useFollowStore.setState({ state });
  renderWithGame(<FollowLine />, { language, snapshot: atTip });
  for (const text of texts) expect(line()).toHaveTextContent(text);
  expect(line()!.textContent).not.toContain('·');
});

it('keeps Fox behind, now or always', async () => {
  useFollowStore.setState({ state: fox({ status: 'minimised', waiting: 2 }) });
  const { requests } = renderWithGame(<FollowLine />, {
    snapshot: atTip,
    answer: (request) => (request.type === 'syncKeepBehind' ? { type: 'ok' } : undefined),
  });
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '后台继续同步' })));
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '总是' })));
  expect(requests.filter((r) => r.type === 'syncKeepBehind')).toEqual([
    { type: 'syncKeepBehind', always: false },
    { type: 'syncKeepBehind', always: true },
  ]);
});

it('opens the new game Fox shows', async () => {
  useFollowStore.setState({ state: fox({ status: 'newGame' }) });
  const { requests } = renderWithGame(<FollowLine />, { snapshot: atTip });
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '打开新对局' })));
  expect(requests.filter((r) => r.type === 'syncReopen')).toHaveLength(1);
});
