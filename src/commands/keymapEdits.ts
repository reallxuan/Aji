import type { OsKind } from '../transport/generated/OsKind';
import { defaultKeymap, MENU_BAR_COMMANDS, type Overrides, resolveKeymap } from './keymap';
import type { CommandId } from './registry';

/** The chords bound to a command, in the keymap's order. */
export function chordsFor(keymap: ReadonlyMap<string, CommandId>, id: CommandId): string[] {
  const chords: string[] = [];
  for (const [chord, command] of keymap) if (command === id) chords.push(chord);
  return chords;
}

/**
 * The chords a person can press for a command: its keymap chords and, on macOS, the menu bar's
 * (which the page never sees, so the keymap does not hold them).
 */
export function shownChords(
  keymap: ReadonlyMap<string, CommandId>,
  os: OsKind | null,
  id: CommandId,
): string[] {
  const chords = chordsFor(keymap, id);
  if (os === 'macos')
    for (const [chord, command] of MENU_BAR_COMMANDS)
      if (command === id && !chords.includes(chord)) chords.push(chord);
  return chords;
}

/** The command a chord runs, or `null`. */
export function owner(keymap: ReadonlyMap<string, CommandId>, chord: string): CommandId | null {
  return keymap.get(chord) ?? null;
}

/** The smallest overrides with the same effect: entries equal to the defaults go. */
function tidy(overrides: Overrides, os: OsKind | null): Overrides {
  const defaults = defaultKeymap(os);
  const kept: Overrides = {};
  for (const [chord, id] of Object.entries(overrides)) {
    if (id === null ? !defaults.has(chord) : defaults.get(chord) === id) continue;
    kept[chord] = id;
  }
  return kept;
}

/** Binds a chord to a command, taking it from any command that had it. */
export function bind(overrides: Overrides, os: OsKind | null, chord: string, id: CommandId) {
  return tidy({ ...overrides, [chord]: id }, os);
}

/** Removes a chord from whatever runs it. */
export function unbind(overrides: Overrides, os: OsKind | null, chord: string): Overrides {
  return tidy({ ...overrides, [chord]: null }, os);
}

/**
 * A command's row back to its defaults: chords added to it go, and its default chords come back,
 * even from another command that took one (`restoreTakes` says which, to ask first).
 */
export function restore(overrides: Overrides, os: OsKind | null, id: CommandId): Overrides {
  const defaults = defaultKeymap(os);
  const next: Overrides = {};
  for (const [chord, value] of Object.entries(overrides)) {
    if (defaults.get(chord) === id || value === id) continue;
    next[chord] = value;
  }
  return tidy(next, os);
}

/** The default chords of a command that another command holds now. */
export function restoreTakes(
  overrides: Overrides,
  os: OsKind | null,
  id: CommandId,
): Array<{ chord: string; from: CommandId }> {
  const keymap = resolveKeymap(os, overrides);
  const takes: Array<{ chord: string; from: CommandId }> = [];
  for (const chord of chordsFor(defaultKeymap(os), id)) {
    const from = keymap.get(chord);
    if (from !== undefined && from !== id) takes.push({ chord, from });
  }
  return takes;
}

/** Whether a command's chords differ from its defaults (the row's dot, M4 design 6.2). */
export function differs(overrides: Overrides, os: OsKind | null, id: CommandId): boolean {
  const now = new Set(chordsFor(resolveKeymap(os, overrides), id));
  const was = chordsFor(defaultKeymap(os), id);
  return now.size !== was.length || was.some((chord) => !now.has(chord));
}
