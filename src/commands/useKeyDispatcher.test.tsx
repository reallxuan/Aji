import { act, fireEvent, screen } from '@testing-library/react';
import { useEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetViewStore, useViewStore } from '../analysis/viewStore';
import { useDeviceStore } from '../device/deviceStore';
import { useEngineStoreApi } from '../engine/engineStore';
import { connectReplay } from '../game/actions';
import { resetGameStore, useGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { useReplayStore } from '../game/replayStore';
import { makeSnapshot } from '../game/testing';
import { createI18n } from '../i18n/createI18n';
import { NavButtons } from '../panel/NavButtons';
import type { EngineState } from '../transport/generated/EngineState';
import type { GameSnapshot } from '../transport/generated/GameSnapshot';
import type { OsKind } from '../transport/generated/OsKind';
import type { Response } from '../transport/generated/Response';
import { defaultKeymap } from './keymap';
import { COMMANDS, runCommand } from './registry';
import { useKeymapStore } from './keymapStore';
import { releaseChord, runChord, useKeyDispatcher } from './useKeyDispatcher';

beforeEach(() => vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'setTimeout'] }));
afterEach(() => {
  vi.useRealTimers();
  resetGameStore();
  resetViewStore();
});

/** Sets the mounted engine store's state; filled in once `Keys` mounts. */
const probe: { setEngine(state: EngineState): void } = { setEngine: () => {} };

function Keys({ main = true }: { main?: boolean }) {
  useKeyDispatcher(main);
  const engine = useEngineStoreApi();
  useEffect(() => {
    probe.setEngine = (state) =>
      engine.getState().applyEvent({ type: 'engineState', engine: state });
  }, [engine]);
  return <input aria-label="field" />;
}

function mount(
  options: { os?: OsKind; snapshot?: GameSnapshot; main?: boolean; pick?: null } = {},
) {
  return renderWithGame(<Keys main={options.main} />, {
    os: options.os ?? 'windows',
    snapshot: options.snapshot,
    files: { pick: options.pick },
  });
}

const frame = async () =>
  act(async () => {
    vi.advanceTimersToNextFrame();
  });
const navigations = (requests: { type: string }[]) =>
  requests.filter((r) => r.type === 'gameNavigate');
const space = (target: Window | Element = window) =>
  fireEvent.keyDown(target, { key: ' ', code: 'Space' });
const engine = (state: EngineState) => act(() => probe.setEngine(state));

describe('navigation keys', () => {
  it('steps with the arrows and jumps with Home and End', async () => {
    const { requests } = mount();
    for (const [key, to] of [
      ['ArrowLeft', 'previous'],
      ['ArrowUp', 'previous'],
      ['ArrowRight', 'next'],
      ['ArrowDown', 'next'],
      ['Home', 'first'],
      ['End', 'last'],
    ]) {
      fireEvent.keyDown(window, { key });
      await frame();
      expect(requests.at(-1)).toEqual({ type: 'gameNavigate', to });
    }
  });

  it('sends one request for a frame of key repeats', async () => {
    const { requests } = mount();
    for (let i = 0; i < 20; i++) fireEvent.keyDown(window, { key: 'ArrowRight', repeat: i > 0 });
    await frame();
    expect(navigations(requests)).toHaveLength(1);
  });

  it('moves ten with PageDown, clamped to the end of the line', async () => {
    const { requests } = mount({ snapshot: makeSnapshot({ moveNumber: 30, lineLength: 45 }) });
    fireEvent.keyDown(window, { key: 'PageDown' });
    await frame();
    expect(requests.at(-1)).toEqual({ type: 'gameNavigate', to: { move: 40 } });
    act(() =>
      useGameStore
        .getState()
        .apply(makeSnapshot({ revision: 500, moveNumber: 40, lineLength: 45 })),
    );
    fireEvent.keyDown(window, { key: 'PageDown' });
    await frame();
    expect(requests.at(-1)).toEqual({ type: 'gameNavigate', to: 'last' });
  });

  it('page down reaches a trailing comment node', async () => {
    const move = makeSnapshot({
      revision: 2,
      node: 1,
      moveNumber: 1,
      lineIndex: 1,
      lineLength: 1,
      atStart: false,
      atEnd: false,
    });
    const comment = {
      ...move,
      revision: 3,
      node: 2,
      lineIndex: 2,
      comment: 'End of the game',
      atEnd: true,
    };
    renderWithGame(<Keys />, {
      snapshot: move,
      answer: (request) =>
        request.type === 'gameNavigate'
          ? { type: 'game', snapshot: request.to === 'last' ? comment : move, warnings: [] }
          : undefined,
    });
    fireEvent.keyDown(window, { key: 'PageDown' });
    await frame();
    expect(useGameStore.getState().snapshot).toMatchObject({
      node: 2,
      moveNumber: 1,
      comment: 'End of the game',
      atEnd: true,
    });
  });

  it('held page keys do not queue a burst', async () => {
    let answer!: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      answer = resolve;
    });
    const snapshot = makeSnapshot({
      moveNumber: 20,
      lineLength: 60,
      atStart: false,
      atEnd: false,
    });
    const { requests } = renderWithGame(<Keys />, {
      snapshot,
      answer: (request) => (request.type === 'gameNavigate' ? pending : undefined),
    });
    fireEvent.keyDown(window, { key: 'PageDown' });
    await frame();
    const first = { type: 'gameNavigate', to: { move: 30 } };
    expect(navigations(requests)).toEqual([first]);
    for (const key of ['PageDown', 'PageUp', 'PageDown']) {
      fireEvent.keyDown(window, { key, repeat: true });
      await frame();
    }
    expect(navigations(requests)).toEqual([first]);
    await act(async () =>
      answer({
        type: 'game',
        snapshot: { ...snapshot, revision: 2, moveNumber: 30 },
        warnings: [],
      }),
    );
    await frame();
    expect(navigations(requests)).toEqual([first]);
    fireEvent.keyDown(window, { key: 'PageUp', repeat: true });
    await frame();
    expect(navigations(requests)).toEqual([first, { type: 'gameNavigate', to: { move: 20 } }]);
  });

  it.each([
    { keys: ['Home', 'PageDown'], to: { move: 30 } },
    { keys: ['PageDown', 'Home'], to: 'first' },
    { keys: ['PageDown', 'Home', 'PageUp'], to: { move: 10 } },
  ])('uses only the last frame navigation after $keys', async ({ keys, to }) => {
    const { requests } = mount({
      snapshot: makeSnapshot({ moveNumber: 20, lineLength: 60, atStart: false, atEnd: false }),
    });
    for (const key of keys) fireEvent.keyDown(window, { key });
    await frame();
    expect(navigations(requests)).toEqual([{ type: 'gameNavigate', to }]);
    fireEvent.keyDown(window, { key: 'PageDown' });
    await frame();
    expect(navigations(requests)).toHaveLength(2);
  });

  it('discards a page scheduled from a superseded replay visit', async () => {
    let answer!: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      answer = resolve;
    });
    const snapshot = makeSnapshot({
      node: 20,
      lineIndex: 20,
      moveNumber: 20,
      lineLength: 60,
      atStart: false,
      atEnd: false,
    });
    const { transport, files, requests } = renderWithGame(<Keys />, {
      snapshot,
      answer: (request) =>
        request.type === 'gameNavigate' && request.to === 'next' ? pending : undefined,
    });
    const disconnect = connectReplay({ transport, files, t: createI18n('zh-CN').t });
    try {
      act(() => useReplayStore.getState().start());
      await act(async () => vi.advanceTimersByTimeAsync(1500));
      const next = { type: 'gameNavigate', to: 'next' };
      expect(navigations(requests)).toEqual([next]);
      fireEvent.keyDown(window, { key: 'PageDown' });
      expect(useReplayStore.getState().playing).toBe(false);
      await act(async () =>
        answer({
          type: 'game',
          snapshot: { ...snapshot, revision: 2, node: 21, lineIndex: 21, moveNumber: 21 },
          warnings: [],
        }),
      );
      await frame();
      expect(navigations(requests)).toEqual([next]);
      fireEvent.keyDown(window, { key: 'PageDown' });
      await frame();
      expect(navigations(requests)).toEqual([next, { type: 'gameNavigate', to: { move: 31 } }]);
    } finally {
      disconnect();
    }
  });

  it('moves ten back with PageUp, stopping at the start', async () => {
    const { requests } = mount({ snapshot: makeSnapshot({ moveNumber: 4, lineLength: 45 }) });
    fireEvent.keyDown(window, { key: 'PageUp' });
    await frame();
    expect(requests.at(-1)).toEqual({ type: 'gameNavigate', to: { move: 0 } });
  });

  it('a modifier makes an arrow no command', async () => {
    const { requests } = mount();
    fireEvent.keyDown(window, { key: 'ArrowRight', shiftKey: true });
    fireEvent.keyDown(window, { key: 'ArrowRight', altKey: true });
    fireEvent.keyDown(window, { key: 'ArrowRight', ctrlKey: true });
    await frame();
    expect(navigations(requests)).toEqual([]);
  });

  it('leaves the arrows alone while settings or the wizard fill the side', async () => {
    const { requests } = mount({ main: false });
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    await frame();
    expect(navigations(requests)).toEqual([]);
  });
});

describe('file chords', () => {
  it('opens with Ctrl+O off macOS, and leaves ⌘O to the macOS menu', async () => {
    const windows = mount({ os: 'windows', pick: null });
    await act(async () => {});
    const picked = vi.spyOn(windows.files, 'pickOpen');
    fireEvent.keyDown(window, { key: 'o', ctrlKey: true });
    await act(async () => {});
    expect(picked).toHaveBeenCalledTimes(1);
    windows.unmount();
    const mac = mount({ os: 'macos', pick: null });
    await act(async () => {});
    const macPicked = vi.spyOn(mac.files, 'pickOpen');
    fireEvent.keyDown(window, { key: 'o', metaKey: true });
    await act(async () => {});
    expect(macPicked).not.toHaveBeenCalled();
  });

  it('the default keymap has the file chords only off macOS', () => {
    expect(defaultKeymap('windows').get('Mod+O')).toBe('file.open');
    expect(defaultKeymap('windows').get('Shift+Mod+S')).toBe('file.saveAs');
    expect(defaultKeymap('linux').get('Mod+N')).toBe('file.new19');
    expect(defaultKeymap('macos').has('Mod+O')).toBe(false);
    expect(defaultKeymap(null).has('Mod+O')).toBe(false);
  });
});

describe('analysis keys', () => {
  it('Space pauses, resumes and continues, and ignores a repeat', () => {
    const { requests } = mount();
    engine({ state: 'analysing', version: '1' });
    space();
    fireEvent.keyDown(window, { key: ' ', code: 'Space', repeat: true });
    engine({ state: 'paused', version: '1' });
    space();
    engine({ state: 'ready', version: '1', limitReached: true });
    space();
    engine({ state: 'ready', version: '1', limitReached: false });
    space();
    expect(requests.map((r) => r.type).filter((t) => t.startsWith('analysis'))).toEqual([
      'analysisPause',
      'analysisResume',
      'analysisContinue',
    ]);
  });

  it('Space keeps working while settings fill the side', () => {
    const { requests } = mount({ main: false });
    engine({ state: 'analysing', version: '1' });
    space();
    expect(requests.map((r) => r.type)).toContain('analysisPause');
  });

  it('F toggles the candidates, ignoring a held key', () => {
    mount();
    fireEvent.keyDown(window, { key: 'f' });
    expect(useViewStore.getState().hidden).toBe(true);
    fireEvent.keyDown(window, { key: 'f', repeat: true });
    expect(useViewStore.getState().hidden).toBe(true);
    fireEvent.keyDown(window, { key: 'F' });
    expect(useViewStore.getState().hidden).toBe(false);
    fireEvent.keyDown(window, { key: 'f', metaKey: true });
    expect(useViewStore.getState().hidden).toBe(false);
  });

  it('Z hides the candidates while held, and ⌘Z is not Z', () => {
    mount();
    fireEvent.keyDown(window, { key: 'z' });
    expect(useViewStore.getState().held).toBe(true);
    fireEvent.keyUp(window, { key: 'z' });
    expect(useViewStore.getState().held).toBe(false);
    fireEvent.keyDown(window, { key: 'z', metaKey: true });
    expect(useViewStore.getState().held).toBe(false);
  });

  it('Z releases on blur', () => {
    mount();
    fireEvent.keyDown(window, { key: 'z' });
    fireEvent.blur(window);
    expect(useViewStore.getState().held).toBe(false);
  });

  it('Z releases when a ⌘ chord starts', () => {
    // macOS swallows Z's key-up once ⌘ is down (M7 minor 9).
    mount();
    fireEvent.keyDown(window, { key: 'z' });
    fireEvent.keyDown(window, { key: 'Meta', metaKey: true });
    expect(useViewStore.getState().held).toBe(false);
  });
});

describe('the dispatcher', () => {
  it('keys in a text field run nothing', async () => {
    const { requests } = mount();
    engine({ state: 'analysing', version: '1' });
    const field = screen.getByRole('textbox', { name: 'field' });
    for (const key of ['ArrowRight', ' ', 'f', 'z', 'Home']) fireEvent.keyDown(field, { key });
    fireEvent.keyDown(field, { key: 'o', ctrlKey: true });
    await frame();
    expect(requests.filter((r) => r.type !== 'appInfo')).toEqual([]);
    expect(useViewStore.getState()).toMatchObject({ hidden: false, held: false });
  });

  it('a key the device keymap binds runs its command; an unknown command is ignored', async () => {
    useDeviceStore.getState().update({ keymap: { J: 'nav.next', K: 'nav.nowhere' } });
    const { requests } = mount();
    fireEvent.keyDown(window, { key: 'j' });
    fireEvent.keyDown(window, { key: 'k' });
    await frame();
    expect(navigations(requests)).toEqual([{ type: 'gameNavigate', to: 'next' }]);
  });

  it('a button and its key run the same command', async () => {
    const snapshot = makeSnapshot({ atStart: false, atEnd: false, hasMoves: true });
    const next = vi.spyOn(COMMANDS.get('nav.next')!, 'run');
    const { requests } = renderWithGame(
      <>
        <Keys />
        <NavButtons />
      </>,
      { snapshot },
    );
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    await frame();
    const button = screen.getByRole('button', { name: '下一手' });
    fireEvent.pointerDown(button, { button: 0 });
    fireEvent.pointerUp(button);
    await frame();
    expect(next).toHaveBeenCalledTimes(2);
    expect(navigations(requests)).toEqual([
      { type: 'gameNavigate', to: 'next' },
      { type: 'gameNavigate', to: 'next' },
    ]);
    next.mockRestore();
  });

  it('runCommand runs a command for touch controls', async () => {
    const { requests } = mount();
    act(() => runCommand('nav.last'));
    await frame();
    expect(requests.at(-1)).toEqual({ type: 'gameNavigate', to: 'last' });
  });
});

it.each(['windows', 'macos'] as const)(
  'binds editing keys on %s and leaves text editing to the field',
  async (os) => {
    const { requests } = mount({
      os,
      snapshot: makeSnapshot({ node: 42, atStart: false, canUndo: true, canRedo: true }),
    });
    await act(async () => {});
    const mod = os === 'macos' ? { metaKey: true } : { ctrlKey: true };
    const other = os === 'macos' ? { ctrlKey: true } : { metaKey: true };
    const field = screen.getByRole('textbox');
    for (const key of ['v', 'b', '[', ']', 'n', 'Delete', 'Backspace', 'Escape']) {
      expect(fireEvent.keyDown(field, { key })).toBe(true);
    }
    expect(fireEvent.keyDown(field, { key: 'z', ...mod })).toBe(true);
    expect(fireEvent.keyDown(window, { key: 'z', ...other })).toBe(true);
    expect(requests.filter((r) => r.type !== 'appInfo')).toEqual([]);
    fireEvent.keyDown(window, { key: 'z', ...mod });
    fireEvent.keyDown(window, { key: 'z', shiftKey: true, ...mod });
    fireEvent.keyDown(window, { key: 'y', ...mod });
    for (const key of ['Delete', 'Backspace', 'v']) fireEvent.keyDown(window, { key });
    await frame();
    expect(requests.filter((r) => r.type === 'gameUndo')).toHaveLength(1);
    expect(requests.filter((r) => r.type === 'gameRedo')).toHaveLength(os === 'macos' ? 1 : 2);
    expect(requests.filter((r) => r.type === 'gameEdit')).toEqual([
      { type: 'gameEdit', edit: { kind: 'deleteFrom', node: 42 } },
      { type: 'gameEdit', edit: { kind: 'deleteFrom', node: 42 } },
      { type: 'gameEdit', edit: { kind: 'tryoutStart' } },
    ]);
    for (const key of ['[', ']', 'b']) {
      fireEvent.keyDown(window, { key });
      await frame();
    }
    expect(navigations(requests)).toEqual(
      ['previousSibling', 'nextSibling', 'mainLine'].map((to) => ({ type: 'gameNavigate', to })),
    );
    expect(defaultKeymap(os).get('N')).toBe('view.moveNumbers');
    expect(defaultKeymap(os).get('Mod+S')).toBe(os === 'macos' ? undefined : 'file.save');
  },
);

it('escape runs the chain in order', async () => {
  const { useModeStore } = await import('../edit/modeStore');
  const { requests } = mount();
  useModeStore.getState().setMode('markup');
  const popover = document.createElement('div');
  popover.setAttribute('data-radix-popper-content-wrapper', '');
  document.body.append(popover);
  fireEvent.keyDown(window, { key: 'Escape' });
  expect(useModeStore.getState().mode).toBe('markup');
  popover.remove();
  fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Escape' });
  expect(useModeStore.getState().mode).toBe('markup');
  fireEvent.keyDown(window, { key: 'Escape' });
  expect(useModeStore.getState().mode).toBe('normal');
  act(() => useGameStore.getState().apply(makeSnapshot({ revision: 2, tryout: 0 })));
  fireEvent.keyDown(window, { key: 'Escape' });
  await frame();
  expect(requests.filter((r) => r.type === 'gameEdit')).toEqual([
    { type: 'gameEdit', edit: { kind: 'tryoutEnd' } },
  ]);
  expect(navigations(requests)).toEqual([]);
  act(() => useGameStore.getState().apply(makeSnapshot({ revision: 200 })));
  fireEvent.keyDown(window, { key: 'Escape' });
  await frame();
  expect(navigations(requests)).toEqual([{ type: 'gameNavigate', to: 'branchPoint' }]);
});

describe('mouse chords and recording (M4 shortcuts)', () => {
  afterEach(() => useKeymapStore.setState({ recording: false }));

  it('nothing runs while recording', async () => {
    const { requests } = mount();
    act(() => useKeymapStore.getState().setRecording(true));
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    expect(runChord('ArrowRight', 'down')).toBe(false);
    await frame();
    expect(navigations(requests)).toEqual([]);
  });

  it('a mouse chord runs its command', async () => {
    useDeviceStore.getState().update({ keymap: { MouseRight: 'nav.previous' } });
    const { requests } = mount();
    let ran = false;
    act(() => {
      ran = runChord('MouseRight', 'down');
    });
    await frame();
    expect(ran).toBe(true);
    expect(navigations(requests)).toEqual([{ type: 'gameNavigate', to: 'previous' }]);
    expect(runChord('MouseMiddle', 'down')).toBe(false);
  });

  it('a main command rests outside the main view', () => {
    useDeviceStore.getState().update({ keymap: { MouseRight: 'nav.previous' } });
    mount({ main: false });
    expect(runChord('MouseRight', 'down')).toBe(false);
  });

  it('a held button ends on release and on blur', () => {
    useDeviceStore.getState().update({ keymap: { MouseMiddle: 'candidates.peek' } });
    mount();
    act(() => void runChord('MouseMiddle', 'down'));
    expect(useViewStore.getState().held).toBe(true);
    act(() => releaseChord('MouseMiddle'));
    expect(useViewStore.getState().held).toBe(false);
    act(() => void runChord('MouseMiddle', 'down'));
    fireEvent.blur(window);
    expect(useViewStore.getState().held).toBe(false);
  });

  it('a held chord ends when its key comes up after its modifier', () => {
    useDeviceStore.getState().update({ keymap: { 'Shift+?': 'candidates.peek' } });
    mount();
    fireEvent.keyDown(document.body, { key: '?', code: 'Slash', shiftKey: true });
    expect(useViewStore.getState().held).toBe(true);
    fireEvent.keyUp(document.body, { key: 'Shift', code: 'ShiftLeft' });
    fireEvent.keyUp(document.body, { key: '/', code: 'Slash' });
    expect(useViewStore.getState().held).toBe(false);
  });

  it('a held Ctrl chord lasts through its repeats, and ends with Ctrl', () => {
    useDeviceStore.getState().update({ keymap: { 'Mod+K': 'candidates.peek' } });
    mount({ os: 'windows' });
    const down = { key: 'k', code: 'KeyK', ctrlKey: true };
    fireEvent.keyDown(document.body, down);
    fireEvent.keyDown(document.body, { ...down, repeat: true });
    expect(useViewStore.getState().held).toBe(true);
    // macOS keeps a ⌘ chord's own key-up to itself; the modifier's release ends the hold.
    fireEvent.keyUp(document.body, { key: 'Control', code: 'ControlLeft' });
    expect(useViewStore.getState().held).toBe(false);
  });

  it('a key typed in a field runs nothing, even when bound', async () => {
    useDeviceStore.getState().update({ keymap: { A: 'nav.next' } });
    const { requests } = mount();
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'a' });
    await frame();
    expect(navigations(requests)).toEqual([]);
  });
});
