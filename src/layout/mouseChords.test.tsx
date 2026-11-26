import { act, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetViewStore, useViewStore } from '../analysis/viewStore';
import { boardGeometry } from '../board/geometry';
import { useKeyDispatcher } from '../commands/useKeyDispatcher';
import { useDeviceStore } from '../device/deviceStore';
import { useModeStore } from '../edit/modeStore';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import { useTreeStore } from '../game/treeStore';
import { resetScoringStore } from '../scoring/scoringStore';
import { MainBoard } from './MainBoard';

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'setTimeout'] });
  resetGameStore();
  resetScoringStore();
  resetViewStore();
  useTreeStore.setState({ tree: null });
});
afterEach(() => {
  vi.useRealTimers();
  useModeStore.setState({ mode: 'normal' });
});

function Keys() {
  useKeyDispatcher(true);
  return null;
}

const at = (x: number, y: number) => {
  const { lines } = boardGeometry(400, 19);
  return { clientX: lines[x], clientY: lines[y] };
};
const area = () => document.querySelector('[data-board]')!;
const surface = () => document.querySelector('[data-board] > div')!;
const frame = async () =>
  act(async () => {
    vi.advanceTimersToNextFrame();
  });
const mouse = (button: number) => ({ button, pointerType: 'mouse', pointerId: 1, ...at(4, 4) });

function mount(keymap: Record<string, string>) {
  useDeviceStore.getState().update({ keymap });
  return renderWithGame(
    <>
      <Keys />
      <MainBoard rect={{ x: 0, y: 0, width: 400, height: 400 }} />
    </>,
    { snapshot: makeSnapshot({ atStart: false, atEnd: false, hasMoves: true }) },
  );
}
const navigations = (requests: { type: string }[]) =>
  requests.filter((r) => r.type === 'gameNavigate');

describe('mouse buttons on the board (M4 shortcuts design 6.4)', () => {
  it('a bound right click steps back, with no menu', async () => {
    const { requests } = mount({ MouseRight: 'nav.previous' });
    fireEvent.pointerDown(surface(), mouse(2));
    const shown = fireEvent.contextMenu(surface(), at(4, 4));
    await frame();
    expect(navigations(requests)).toEqual([{ type: 'gameNavigate', to: 'previous' }]);
    expect(shown).toBe(false);
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('an unbound right click opens the point menu as before', () => {
    mount({});
    fireEvent.pointerDown(surface(), mouse(2));
    fireEvent.contextMenu(surface(), at(4, 4));
    expect(screen.getByRole('menuitem', { name: '在这里试下' })).toBeVisible();
  });

  it('a modifier makes another chord', async () => {
    const { requests } = mount({ 'Shift+MouseRight': 'nav.previous' });
    fireEvent.pointerDown(surface(), mouse(2));
    fireEvent.contextMenu(surface(), at(4, 4));
    await frame();
    expect(navigations(requests)).toEqual([]);
    expect(screen.getByRole('menuitem', { name: '在这里试下' })).toBeVisible();
  });

  it('right click in setup keeps its menu', async () => {
    const { requests } = mount({ MouseRight: 'nav.previous' });
    act(() => useModeStore.setState({ mode: 'setup' }));
    fireEvent.pointerDown(surface(), mouse(2));
    fireEvent.contextMenu(surface(), at(4, 4));
    await frame();
    expect(navigations(requests)).toEqual([]);
  });

  it('right click in markup runs nothing', async () => {
    const { requests } = mount({ MouseRight: 'nav.previous' });
    act(() => useModeStore.setState({ mode: 'markup' }));
    fireEvent.pointerDown(surface(), mouse(2));
    fireEvent.contextMenu(surface(), at(4, 4));
    await frame();
    expect(navigations(requests)).toEqual([]);
  });

  it('a touch long press never runs a mouse chord', async () => {
    const { requests } = mount({ MouseRight: 'nav.previous' });
    const touch = { pointerType: 'touch', pointerId: 2, ...at(4, 4) };
    fireEvent.pointerDown(surface(), touch);
    act(() => vi.advanceTimersByTime(600));
    await frame();
    expect(navigations(requests)).toEqual([]);
    expect(screen.getByRole('menuitem', { name: '在这里试下' })).toBeVisible();
  });

  it('a middle click runs its command and blocks autoscroll', async () => {
    const { requests } = mount({ MouseMiddle: 'nav.next' });
    fireEvent.pointerDown(surface(), mouse(1));
    expect(fireEvent.mouseDown(surface(), mouse(1))).toBe(false);
    await frame();
    expect(navigations(requests)).toEqual([{ type: 'gameNavigate', to: 'next' }]);
  });

  it('release off the board ends a hold', () => {
    mount({ MouseMiddle: 'candidates.peek' });
    fireEvent.pointerDown(surface(), mouse(1));
    expect(useViewStore.getState().held).toBe(true);
    fireEvent.pointerUp(window, mouse(1));
    expect(useViewStore.getState().held).toBe(false);
  });

  it('the side buttons are chords too', async () => {
    const { requests } = mount({ MouseBack: 'nav.previous', MouseForward: 'nav.next' });
    fireEvent.pointerDown(area(), mouse(3));
    await frame();
    fireEvent.pointerDown(area(), mouse(4));
    await frame();
    expect(navigations(requests)).toEqual([
      { type: 'gameNavigate', to: 'previous' },
      { type: 'gameNavigate', to: 'next' },
    ]);
  });
});
