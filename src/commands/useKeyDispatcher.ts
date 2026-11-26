import { useCallback, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { useOs } from '../app/useOs';
import { useDeviceStore } from '../device/deviceStore';
import { useEngineStoreApi } from '../engine/engineStore';
import { busy } from '../game/busy';
import { useActionContext } from '../game/useActionContext';
import { useFrameNavigate } from '../game/useFrameNavigate';
import { chordOf, keyName, resolveKeymap } from './keymap';
import { useKeymapStore } from './keymapStore';
import {
  COMMANDS,
  type Command,
  type CommandContext,
  type CommandId,
  type Phase,
  setCommandContext,
} from './registry';

/** The context a command runs in, from the providers around the caller. */
export function useCommandContext(): CommandContext {
  const actions = useActionContext();
  const engine = useEngineStoreApi();
  const go = useFrameNavigate();
  const os = useOs();
  return useMemo(() => ({ actions, engine, go, os }), [actions, engine, go, os]);
}

/** Runs commands from a button: the same commands the keys run, in the button's own context. */
export function useRunCommand(): (id: CommandId, phase?: Phase) => void {
  const ctx = useCommandContext();
  return useCallback(
    (id, phase = 'down') => {
      const command = COMMANDS.get(id);
      if (command && !(command.kind === 'press' && phase === 'up')) command.run(ctx, phase);
    },
    [ctx],
  );
}

type DispatchState = { ctx: CommandContext; keymap: Map<string, CommandId>; main: boolean };

/** The mounted dispatcher's state and held commands, for chords that are not keys (mouse buttons). */
let live: { state: { current: DispatchState }; held: Map<string, Command> } | null = null;

/**
 * Runs a chord from outside the keyboard (a mouse button on the board, M4 shortcuts design 6.4)
 * under a key's rules: the `main` scope, and nothing while the editor records. A held command
 * lasts until `releaseChord` or blur. Returns whether a command ran.
 */
export function runChord(chord: string, phase: Phase): boolean {
  if (phase === 'up') {
    releaseChord(chord);
    return false;
  }
  if (!live || useKeymapStore.getState().recording) return false;
  const { ctx, keymap, main } = live.state.current;
  const id = keymap.get(chord);
  const command = id && COMMANDS.get(id);
  if (!command || (command.scope === 'main' && !main)) return false;
  if (command.kind === 'hold') live.held.set(chord, command);
  command.run(ctx, 'down');
  return true;
}

/** Ends a chord's held command, if it holds one. */
export function releaseChord(chord: string): void {
  const command = live?.held.get(chord);
  if (!live || !command) return;
  live.held.delete(chord);
  command.run(live.state.current.ctx, 'up');
}

/** Whether a chord runs anything in the mounted dispatcher's keymap. */
export function chordBound(chord: string): boolean {
  return live?.state.current.keymap.has(chord) ?? false;
}

/**
 * Every key goes through here (P2 M1 design 5.11): a chord is looked up in the keymap and runs
 * its command. Keys typed in a field, or in an open menu or dialog, run nothing. `main` is false
 * while the wizard, settings or About fill the side; the board's commands rest then. A held
 * command lets go on its key's release, when a ⌘ or Ctrl chord starts (macOS swallows the
 * release then), and when the window loses focus.
 */
export function useKeyDispatcher(main: boolean): void {
  const ctx = useCommandContext();
  const overrides = useDeviceStore((s) => s.settings.keymap);
  const keymap = useMemo(() => resolveKeymap(ctx.os, overrides), [ctx.os, overrides]);
  const state = useRef<DispatchState>({ ctx, keymap, main });
  useLayoutEffect(() => {
    state.current = { ctx, keymap, main };
    setCommandContext(ctx);
  });
  useEffect(() => () => setCommandContext(null), []);

  useEffect(() => {
    // Held commands by physical key (its code: a key's character changes when a modifier goes up
    // first), and keys whose release must not reach a focused button.
    const held = new Map<string, Command>();
    const handled = new Set<string>();
    const release = () => {
      for (const command of held.values()) command.run(state.current.ctx, 'up');
      held.clear();
    };

    const mine = { state, held };
    live = mine;

    const physical = (event: KeyboardEvent) => event.code || keyName(event.key);
    const onDown = (event: KeyboardEvent) => {
      // A ⌘ or Ctrl chord starting lets go of what was held; its own repeats do not.
      if ((event.metaKey || event.ctrlKey) && !event.repeat) release();
      if (event.defaultPrevented || busy(event.target)) return;
      if (useKeymapStore.getState().recording) return;
      const { ctx, keymap, main } = state.current;
      const id = keymap.get(chordOf(event, ctx.os));
      const command = id && COMMANDS.get(id);
      if (!command || (command.scope === 'main' && !main)) return;
      event.preventDefault();
      const key = physical(event);
      handled.add(key);
      if (event.repeat && !command.repeats) return;
      if (command.kind === 'hold') held.set(key, command);
      command.run(ctx, 'down');
    };
    const onUp = (event: KeyboardEvent) => {
      // macOS keeps a key's release to itself while ⌘ is down, so ⌘ or Ctrl going up ends holds.
      if (event.key === 'Meta' || event.key === 'Control') release();
      const key = physical(event);
      const command = held.get(key);
      if (command) {
        held.delete(key);
        command.run(state.current.ctx, 'up');
      }
      // A Space handled on its way down must not also press the focused button on its way up.
      if (handled.delete(key)) event.preventDefault();
    };
    window.addEventListener('keydown', onDown);
    window.addEventListener('keyup', onUp);
    window.addEventListener('blur', release);
    return () => {
      window.removeEventListener('keydown', onDown);
      window.removeEventListener('keyup', onUp);
      window.removeEventListener('blur', release);
      release();
      if (live === mine) live = null;
    };
  }, []);
}
