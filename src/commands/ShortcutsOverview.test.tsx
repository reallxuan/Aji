import { act, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useDeviceStore } from '../device/deviceStore';
import { createEngineStore } from '../engine/engineStore';
import { runMenuCommand } from '../game/actions';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import { PanelHeader } from '../panel/PanelHeader';
import { GROUPS } from './groups';
import { COMMAND_IDS } from './registry';
import { useOverviewStore } from './overviewStore';
import { ShortcutsOverview } from './ShortcutsOverview';
import { useKeyDispatcher } from './useKeyDispatcher';

beforeEach(() => vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'setTimeout'] }));
afterEach(() => {
  vi.useRealTimers();
  resetGameStore();
  act(() => useOverviewStore.getState().hide());
});

function Keys() {
  useKeyDispatcher(true);
  return null;
}

function mount(options: { os?: 'windows' | 'macos'; tryout?: boolean } = {}) {
  return renderWithGame(
    <>
      <Keys />
      <ShortcutsOverview />
    </>,
    {
      os: options.os ?? 'windows',
      snapshot: makeSnapshot({ tryout: options.tryout ? 0 : null, atStart: false }),
    },
  );
}
const overview = () => screen.queryByRole('dialog', { name: '快捷键一览' });
const settle = () => act(async () => {});

describe('the shortcut overview (M4 shortcuts design 6.6)', () => {
  it('lists only bound commands by group', async () => {
    mount();
    await settle();
    act(() => useOverviewStore.getState().toggle());
    const nav = within(overview()!).getByRole('group', { name: '导航' });
    const previous = within(nav).getByText('上一手').closest('li')!;
    expect([...previous.querySelectorAll('kbd')].map((k) => k.textContent)).toEqual(['←', '↑']);
    expect(within(overview()!).queryByText('下第一推荐点')).toBeNull();
    expect(screen.getByText('在 设置 → 快捷键 中修改')).toBeVisible();
    act(() => useDeviceStore.getState().update({ keymap: { ArrowLeft: null, ArrowUp: null } }));
    expect(within(overview()!).queryByText('上一手')).toBeNull();
  });

  it('lists the menu bar keys on macOS', async () => {
    mount({ os: 'macos' });
    await settle();
    act(() => useOverviewStore.getState().toggle());
    const open = within(overview()!).getByText('打开棋谱…').closest('li')!;
    expect([...open.querySelectorAll('kbd')].map((k) => k.textContent)).toEqual(['⌘O']);
  });

  it('a held key shows it and its release hides it', async () => {
    useDeviceStore.getState().update({ keymap: { X: 'help.shortcuts' } });
    mount();
    await settle();
    fireEvent.keyDown(document.body, { key: 'x' });
    expect(overview()).toBeVisible();
    fireEvent.keyDown(document.body, { key: 'x', repeat: true });
    expect(overview()).toBeVisible();
    fireEvent.keyUp(document.body, { key: 'x' });
    expect(overview()).toBeNull();
  });

  it('opened from a menu it stays until Esc, and Esc runs nothing else', async () => {
    const { requests } = mount({ tryout: true });
    await settle();
    act(() => useOverviewStore.getState().toggle());
    fireEvent.keyUp(document.body, { key: 'x' });
    expect(overview()).toBeVisible();
    fireEvent.keyDown(document.body, { key: 'Escape' });
    await act(async () => vi.advanceTimersToNextFrame());
    expect(overview()).toBeNull();
    expect(requests.filter((r) => r.type === 'gameNavigate' || r.type === 'gameEdit')).toEqual([]);
  });

  it('opened from a menu, it keeps the board keys from acting behind it', async () => {
    const { requests } = mount();
    await settle();
    act(() => useOverviewStore.getState().toggle());
    for (const key of ['Delete', 'ArrowRight', 'v']) fireEvent.keyDown(document.body, { key });
    await act(async () => vi.advanceTimersToNextFrame());
    expect(requests.filter((r) => r.type === 'gameNavigate' || r.type === 'gameEdit')).toEqual([]);
    expect(overview()).toBeVisible();
  });

  it('its own key still closes it when opened from a menu', async () => {
    useDeviceStore.getState().update({ keymap: { X: 'help.shortcuts' } });
    mount();
    await settle();
    act(() => useOverviewStore.getState().toggle());
    fireEvent.keyDown(document.body, { key: 'x' });
    expect(overview()).toBeNull();
  });

  it('a click closes it', async () => {
    mount();
    await settle();
    act(() => useOverviewStore.getState().toggle());
    fireEvent.click(overview()!);
    expect(overview()).toBeNull();
  });

  it('the command again closes it', () => {
    act(() => useOverviewStore.getState().toggle());
    act(() => useOverviewStore.getState().toggle());
    expect(useOverviewStore.getState().open).toBe(false);
  });

  it('the 视图 menu opens it', async () => {
    renderWithGame(<PanelHeader />, { os: 'windows' });
    await settle();
    await act(async () => {
      fireEvent.keyDown(screen.getByRole('button', { name: '视图' }), { key: 'Enter' });
    });
    await act(async () => {
      fireEvent.click(
        within(screen.getByRole('menu')).getByRole('menuitem', { name: '快捷键一览' }),
      );
    });
    expect(useOverviewStore.getState().open).toBe(true);
  });

  it('the native 显示 menu opens it', async () => {
    await runMenuCommand({} as never, 'shortcuts', createEngineStore());
    expect(useOverviewStore.getState().open).toBe(true);
  });
});

describe('groups', () => {
  it('every command is in exactly one group, in the registry order', () => {
    const grouped = GROUPS.flatMap((g) => g.ids);
    expect([...grouped].sort()).toEqual([...COMMAND_IDS].sort());
    for (const group of GROUPS)
      expect(group.ids).toEqual(COMMAND_IDS.filter((id) => group.ids.includes(id)));
    expect(GROUPS.map((g) => g.key)).toEqual([
      'nav',
      'analysis',
      'edit',
      'view',
      'file',
      'engine',
      'help',
    ]);
  });
});
