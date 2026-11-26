import type { TFunction } from 'i18next';
import type { OsKind } from '../transport/generated/OsKind';
import { type CommandId, isCommandId } from './registry';

/** The stored keymap: chord to command id, or to `null` for a default removed (M4 design 6.2). */
export type Overrides = Record<string, string | null>;

/** The modifiers of a key or mouse event, in the keymap's fixed order. */
function modifiers(event: KeyboardEvent | MouseEvent, os: OsKind | null): string[] {
  const mac = os === 'macos';
  const parts: string[] = [];
  if (event.shiftKey) parts.push('Shift');
  if (event.altKey) parts.push('Alt');
  if (mac ? event.metaKey : event.ctrlKey) parts.push('Mod');
  if (mac ? event.ctrlKey : event.metaKey) parts.push(mac ? 'Ctrl' : 'Meta');
  return parts;
}

/**
 * A key as a chord string: modifiers in a fixed order, then the key, as in `ArrowLeft`, `Mod+O`
 * or `Shift+Mod+S`. `Mod` is ⌘ on macOS and Ctrl elsewhere; letters are upper case.
 */
export function chordOf(event: KeyboardEvent, os: OsKind | null): string {
  return [...modifiers(event, os), keyName(event.key)].join('+');
}

/** The mouse buttons a chord can name (M4 design 6.1); the left button is never one. */
export const MOUSE_BUTTONS: Readonly<
  Record<number, 'MouseMiddle' | 'MouseRight' | 'MouseBack' | 'MouseForward'>
> = { 1: 'MouseMiddle', 2: 'MouseRight', 3: 'MouseBack', 4: 'MouseForward' };

/**
 * A mouse button as a chord, as in `Shift+MouseMiddle`; `null` for a button no chord names.
 * `button` overrides the event's, for a `contextmenu` event, which is always the right button.
 */
export function mouseChordOf(
  event: MouseEvent,
  os: OsKind | null,
  button = event.button,
): string | null {
  const name = MOUSE_BUTTONS[button];
  return name ? [...modifiers(event, os), name].join('+') : null;
}

const MODIFIERS = ['Shift', 'Alt', 'Mod', 'Ctrl', 'Meta'] as const;
type Modifier = (typeof MODIFIERS)[number];

/** A chord's modifiers and key; the key may itself be `+`. */
function parseChord(chord: string): { mods: Modifier[]; key: string } {
  const mods: Modifier[] = [];
  let rest = chord;
  for (const mod of MODIFIERS)
    if (rest.startsWith(`${mod}+`) && rest.length > mod.length + 1) {
      mods.push(mod);
      rest = rest.slice(mod.length + 1);
    }
  return { mods, key: rest };
}

const MAC_GLYPHS: Record<Modifier, string> = {
  Shift: '⇧',
  Alt: '⌥',
  Mod: '⌘',
  Ctrl: '⌃',
  Meta: '⌘',
};
const OTHER_ORDER: readonly Modifier[] = ['Mod', 'Shift', 'Alt', 'Meta'];
const OTHER_NAMES: Record<Modifier, string> = {
  Mod: 'Ctrl',
  Shift: 'Shift',
  Alt: 'Alt',
  Meta: 'Meta',
  Ctrl: 'Ctrl',
};
const ARROWS: Record<string, string> = {
  ArrowLeft: '←',
  ArrowRight: '→',
  ArrowUp: '↑',
  ArrowDown: '↓',
};

/**
 * A chord as the system writes it (M4 design 6.1): `⇧⌘S` on macOS, `Ctrl+Shift+S` elsewhere,
 * arrows as arrows and mouse buttons in words. Every label of a key goes through this.
 */
export function formatChord(chord: string, os: OsKind | null, t: TFunction): string {
  const { mods, key } = parseChord(chord);
  const shown = ARROWS[key] ?? (key.startsWith('Mouse') ? t(`shortcuts.mouse.${key}`) : key);
  if (os === 'macos') return mods.map((m) => MAC_GLYPHS[m]).join('') + shown;
  const ordered = OTHER_ORDER.filter((m) => mods.includes(m)).map((m) => OTHER_NAMES[m]);
  return [...ordered, shown].join('+');
}

/**
 * The chords macOS's menu bar answers before the page sees them, mirrored from
 * `src-tauri/src/platform/menu.rs` (a test keeps the two in step). ⌘Q is the system's.
 */
export const MENU_BAR_COMMANDS: ReadonlyMap<string, CommandId> = new Map([
  ['Mod+N', 'file.new19'],
  ['Mod+O', 'file.open'],
  ['Mod+S', 'file.save'],
  ['Shift+Mod+S', 'file.saveAs'],
  ['Mod+Z', 'edit.undo'],
  ['Shift+Mod+Z', 'edit.redo'],
  ['Shift+Mod+A', 'analysis.game'],
]);
export const MENU_BAR_CHORDS: ReadonlySet<string> = new Set(MENU_BAR_COMMANDS.keys());

const NEVER_KEYS = new Set(['Escape', 'Tab', 'Shift', 'Control', 'Alt', 'Meta']);
const MAC_SYSTEM = new Set(['Mod+Q', 'Mod+H', 'Mod+M']);
const OTHER_SYSTEM = new Set(['Alt+F4']);

/** Why a chord cannot become a shortcut on this system (M4 design 6.3), or `null` if it can. */
export function refusal(chord: string, os: OsKind | null): 'menuBar' | 'reserved' | null {
  const mac = os === 'macos';
  if (NEVER_KEYS.has(parseChord(chord).key)) return 'reserved';
  if ((mac ? MAC_SYSTEM : OTHER_SYSTEM).has(chord)) return 'reserved';
  if (mac && MENU_BAR_CHORDS.has(chord)) return 'menuBar';
  return null;
}

/** `event.key` as a keymap names it: Space for ' ', letters upper case. */
export function keyName(key: string): string {
  if (key === ' ') return 'Space';
  return key.length === 1 ? key.toUpperCase() : key;
}

const BOARD: Array<[string, CommandId]> = [
  ['V', 'edit.tryout'],
  ['Delete', 'edit.deleteFrom'],
  ['Backspace', 'edit.deleteFrom'],
  ['[', 'nav.previousSibling'],
  [']', 'nav.nextSibling'],
  ['B', 'nav.mainLine'],
  ['Escape', 'nav.escape'],
  ['N', 'view.moveNumbers'],
  ['ArrowLeft', 'nav.previous'],
  ['ArrowUp', 'nav.previous'],
  ['ArrowRight', 'nav.next'],
  ['ArrowDown', 'nav.next'],
  ['Home', 'nav.first'],
  ['End', 'nav.last'],
  ['PageUp', 'nav.pageBack'],
  ['PageDown', 'nav.pageForward'],
  ['Space', 'analysis.toggle'],
  ['F', 'candidates.toggleHidden'],
  ['Z', 'candidates.peek'],
  ['T', 'estimate.toggle'],
];

const FILE: Array<[string, CommandId]> = [
  ['Mod+S', 'file.save'],
  ['Mod+Y', 'edit.redo'],
  ['Mod+O', 'file.open'],
  ['Shift+Mod+S', 'file.saveAs'],
  ['Mod+N', 'file.new19'],
];

/**
 * The keys out of the box (P2 M1 design 5.11). On macOS, and until the system is known, the file
 * chords are left out: the native menu bar owns ⌘O, ⇧⌘S and ⌘N, and ⇧⌘A (分析全局…, P2 M2).
 * Elsewhere 分析全局… has no key.
 */
export function defaultKeymap(os: OsKind | null): Map<string, CommandId> {
  const map = new Map(BOARD);
  if (os !== null) {
    map.set('Mod+Z', 'edit.undo');
    map.set('Shift+Mod+Z', 'edit.redo');
    if (os !== 'macos') for (const [chord, id] of FILE) map.set(chord, id);
  }
  return map;
}

/**
 * The defaults with the device's overrides on top (M4 design 6.2): `null` removes a chord, and an
 * entry naming no command or no well-formed chord is skipped on its own. On macOS an entry for a
 * menu bar chord is skipped too, since the menu bar answers it first.
 */
export function resolveKeymap(os: OsKind | null, overrides: Overrides): Map<string, CommandId> {
  const keymap = defaultKeymap(os);
  for (const [chord, id] of Object.entries(overrides)) {
    if (!/^\S+$/.test(chord) || (os === 'macos' && MENU_BAR_CHORDS.has(chord))) continue;
    if (id === null) keymap.delete(chord);
    else if (typeof id === 'string' && isCommandId(id)) keymap.set(chord, id);
  }
  return keymap;
}
