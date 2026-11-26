import { act, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useOverviewStore } from '../commands/overviewStore';
import { useKeymapStore } from '../commands/keymapStore';
import { COMMAND_IDS } from '../commands/registry';
import { useKeyDispatcher } from '../commands/useKeyDispatcher';
import { useDeviceStore } from '../device/deviceStore';
import { useConsoleSheet } from '../engine/openConsole';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import type { OsKind } from '../transport/generated/OsKind';
import { ShortcutsEditor } from './ShortcutsSection';

let fine = true;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'setTimeout'] });
  fine = true;
  window.matchMedia = ((query: string) => ({
    matches: query === '(any-pointer: fine)' ? fine : false,
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as unknown as typeof window.matchMedia;
});
afterEach(() => {
  vi.useRealTimers();
  resetGameStore();
  act(() => {
    useOverviewStore.getState().hide();
    useConsoleSheet.setState({ narrow: false });
  });
});

function Keys() {
  useKeyDispatcher(true);
  return null;
}

async function mount(os: OsKind = 'windows') {
  const result = renderWithGame(
    <>
      <Keys />
      <ShortcutsEditor />
      <input aria-label="elsewhere" />
    </>,
    { os, snapshot: makeSnapshot({ atStart: false, atEnd: false, hasMoves: true }) },
  );
  await act(async () => {});
  return result;
}
const keymap = () => useDeviceStore.getState().settings.keymap;
const row = (name: string) => screen.getByRole('listitem', { name });
const chips = (name: string) =>
  [...row(name).querySelectorAll('kbd')].map((k) => k.textContent ?? '');
const record = (name: string) =>
  fireEvent.click(within(row(name)).getByRole('button', { name: '添加按键' }));

describe('the 快捷键 section (M4 shortcuts design 6.3)', () => {
  it('lists every command in its group', async () => {
    await mount();
    const groups = screen.getAllByRole('group');
    expect(groups.map((g) => g.getAttribute('aria-label'))).toEqual([
      '导航',
      '分析',
      '编辑',
      '视图',
      '文件',
      '引擎',
      '帮助',
    ]);
    expect(screen.getAllByRole('listitem')).toHaveLength(COMMAND_IDS.length);
    expect(chips('上一手')).toEqual(['←', '↑']);
    expect(chips('下第一推荐点')).toEqual(['无']);
  });

  it('records a key, which runs nothing', async () => {
    const { requests } = await mount();
    record('试下');
    expect(within(row('试下')).getByText('按下按键…')).toBeVisible();
    expect(useKeymapStore.getState().recording).toBe(true);
    fireEvent.keyDown(document.body, { key: 'k' });
    expect(keymap()).toEqual({ K: 'edit.tryout' });
    expect(chips('试下')).toEqual(['V', 'K']);
    expect(useKeymapStore.getState().recording).toBe(false);
    expect(requests.filter((r) => r.type === 'gameEdit')).toEqual([]);
    // A key that is bound asks to move, and does not also run its command.
    record('试下');
    fireEvent.keyDown(document.body, { key: 'ArrowRight' });
    await act(async () => vi.advanceTimersToNextFrame());
    expect(screen.getByRole('dialog')).toHaveTextContent('→ 已用于「下一手」。');
    expect(requests.filter((r) => r.type === 'gameNavigate')).toEqual([]);
  });

  it('waits past a modifier held alone', async () => {
    await mount();
    record('试下');
    fireEvent.keyDown(document.body, { key: 'Shift', shiftKey: true });
    expect(useKeymapStore.getState().recording).toBe(true);
    fireEvent.keyDown(document.body, { key: 'K', shiftKey: true });
    expect(keymap()).toEqual({ 'Shift+K': 'edit.tryout' });
  });

  it('a taken key asks first', async () => {
    await mount();
    record('试下');
    fireEvent.keyDown(document.body, { key: 'n' });
    const ask = screen.getByRole('dialog');
    expect(ask).toHaveTextContent('N 已用于「显示或隐藏手数」。');
    expect(ask).toHaveTextContent('改给「试下」后，「显示或隐藏手数」就没有这个键了。');
    fireEvent.click(within(ask).getByRole('button', { name: '取消' }));
    expect(keymap()).toEqual({});
    record('试下');
    fireEvent.keyDown(document.body, { key: 'n' });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: '改给试下' }));
    expect(keymap()).toEqual({ N: 'edit.tryout' });
    expect(chips('显示或隐藏手数')).toEqual(['无']);
  });

  it('Esc cancels recording, and runs nothing', async () => {
    await mount();
    record('试下');
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(useKeymapStore.getState().recording).toBe(false);
    expect(screen.queryByText('按下按键…')).toBeNull();
    expect(keymap()).toEqual({});
  });

  it('a click elsewhere cancels recording', async () => {
    await mount();
    record('试下');
    fireEvent.pointerDown(document.body, { button: 0, pointerType: 'mouse' });
    expect(useKeymapStore.getState().recording).toBe(false);
  });

  it('refuses reserved keys', async () => {
    await mount();
    record('试下');
    fireEvent.keyDown(document.body, { key: 'Tab' });
    expect(screen.getByRole('status')).toHaveTextContent('这个键不能用作快捷键。');
    expect(keymap()).toEqual({});
  });

  it('typing in another field is not recorded', async () => {
    await mount();
    record('试下');
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'elsewhere' }), { key: 'k' });
    expect(keymap()).toEqual({});
    expect(useKeymapStore.getState().recording).toBe(true);
  });

  it('a mouse button records', async () => {
    await mount();
    record('下第一推荐点');
    fireEvent.pointerDown(row('下第一推荐点'), { button: 1, pointerType: 'mouse' });
    expect(keymap()).toEqual({ MouseMiddle: 'analysis.playBest' });
    expect(chips('下第一推荐点')).toEqual(['中键']);
  });

  it('removes and restores a row', async () => {
    await mount();
    fireEvent.click(within(row('上一手')).getByRole('button', { name: '移除 ↑' }));
    expect(chips('上一手')).toEqual(['←']);
    expect(within(row('上一手')).getByLabelText('已修改')).toBeInTheDocument();
    expect(keymap()).toEqual({ ArrowUp: null });
    fireEvent.click(within(row('上一手')).getByRole('button', { name: '恢复默认' }));
    expect(chips('上一手')).toEqual(['←', '↑']);
    expect(within(row('上一手')).queryByLabelText('已修改')).toBeNull();
    expect(within(row('上一手')).queryByRole('button', { name: '恢复默认' })).toBeNull();
  });

  it('restore asks when it takes a key back', async () => {
    useDeviceStore.getState().update({ keymap: { V: 'view.moveNumbers' } });
    await mount();
    expect(chips('试下')).toEqual(['无']);
    fireEvent.click(within(row('试下')).getByRole('button', { name: '恢复默认' }));
    const ask = screen.getByRole('dialog');
    expect(ask).toHaveTextContent('V 已用于「显示或隐藏手数」。');
    fireEvent.click(within(ask).getByRole('button', { name: '改给试下' }));
    expect(keymap()).toEqual({});
  });

  it('restore all asks, then clears', async () => {
    useDeviceStore.getState().update({ keymap: { ArrowUp: null, K: 'nav.next' } });
    await mount();
    fireEvent.click(screen.getByRole('button', { name: '全部恢复默认' }));
    const ask = screen.getByRole('dialog');
    expect(ask).toHaveTextContent('所有快捷键都会恢复为默认。');
    fireEvent.click(within(ask).getByRole('button', { name: '全部恢复默认' }));
    expect(keymap()).toEqual({});
  });

  it('greys the menu bar keys on macOS', async () => {
    await mount('macos');
    expect(chips('打开棋谱…')).toEqual(['⌘O']);
    expect(within(row('打开棋谱…')).queryByRole('button', { name: /移除/ })).toBeNull();
    expect(within(row('撤销')).queryByRole('button', { name: /移除/ })).toBeNull();
  });

  it('the menu bar keys are ordinary elsewhere', async () => {
    await mount('windows');
    expect(chips('打开棋谱…')).toEqual(['Ctrl+O']);
    expect(within(row('打开棋谱…')).getByRole('button', { name: '移除 Ctrl+O' })).toBeVisible();
  });

  it('is read-only on a phone with no keyboard or mouse', async () => {
    fine = false;
    act(() => useConsoleSheet.setState({ narrow: true }));
    await mount();
    expect(screen.queryByRole('button', { name: '添加按键' })).toBeNull();
    expect(screen.queryByRole('button', { name: /移除/ })).toBeNull();
    expect(screen.queryByRole('button', { name: '全部恢复默认' })).toBeNull();
    expect(screen.getByText('请在有键盘的设备上修改')).toBeVisible();
  });

  it('a wide window edits even with a coarse pointer', async () => {
    fine = false;
    await mount();
    expect(screen.getAllByRole('button', { name: '添加按键' }).length).toBeGreaterThan(0);
  });

  it('opens the overview', async () => {
    await mount();
    fireEvent.click(screen.getByRole('button', { name: '查看全部快捷键' }));
    expect(useOverviewStore.getState().open).toBe(true);
  });
});
