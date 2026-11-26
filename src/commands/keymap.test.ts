import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { createI18n } from '../i18n/createI18n';
import {
  defaultKeymap,
  formatChord,
  MENU_BAR_CHORDS,
  mouseChordOf,
  refusal,
  resolveKeymap,
} from './keymap';

const mouse = (init: MouseEventInit) => new MouseEvent('mousedown', init);

describe('chords', () => {
  it('mouse chords carry modifiers', () => {
    expect(mouseChordOf(mouse({ button: 1, shiftKey: true }), 'windows')).toBe('Shift+MouseMiddle');
    expect(mouseChordOf(mouse({ button: 2, metaKey: true }), 'macos')).toBe('Mod+MouseRight');
    expect(mouseChordOf(mouse({ button: 3 }), 'windows')).toBe('MouseBack');
    expect(mouseChordOf(mouse({ button: 4 }), 'windows')).toBe('MouseForward');
    expect(mouseChordOf(mouse({ button: 0 }), 'windows')).toBeNull();
  });

  it('formats per system', () => {
    const t = createI18n('zh-CN').t;
    expect(formatChord('Shift+Mod+S', 'macos', t)).toBe('⇧⌘S');
    expect(formatChord('Shift+Mod+S', 'windows', t)).toBe('Ctrl+Shift+S');
    expect(formatChord('Alt+Ctrl+K', 'macos', t)).toBe('⌥⌃K');
    expect(formatChord('ArrowLeft', 'windows', t)).toBe('←');
    expect(formatChord('ArrowUp', 'macos', t)).toBe('↑');
    expect(formatChord('MouseRight', 'macos', t)).toBe('右键');
    expect(formatChord('Shift+MouseMiddle', 'linux', t)).toBe('Shift+中键');
    expect(formatChord('MouseBack', 'macos', createI18n('en').t)).toBe('Mouse back');
  });

  it('refuses reserved and menu bar chords', () => {
    expect(refusal('Escape', 'macos')).toBe('reserved');
    expect(refusal('Tab', 'windows')).toBe('reserved');
    expect(refusal('Shift', 'windows')).toBe('reserved');
    expect(refusal('Mod+Q', 'macos')).toBe('reserved');
    expect(refusal('Mod+H', 'macos')).toBe('reserved');
    expect(refusal('Mod+O', 'macos')).toBe('menuBar');
    expect(refusal('Mod+O', 'windows')).toBeNull();
    expect(refusal('Alt+F4', 'windows')).toBe('reserved');
    expect(refusal('K', 'macos')).toBeNull();
  });
});

describe('resolveKeymap', () => {
  it('null removes a default', () => {
    const keymap = resolveKeymap('windows', { ArrowUp: null });
    expect(keymap.has('ArrowUp')).toBe(false);
    expect(keymap.get('ArrowLeft')).toBe('nav.previous');
  });

  it('bad entries are dropped one by one', () => {
    const keymap = resolveKeymap('windows', { F: 'nope', '': 'nav.next', X: 'nav.next' });
    expect(keymap.get('F')).toBe('candidates.toggleHidden');
    expect(keymap.has('')).toBe(false);
    expect(keymap.get('X')).toBe('nav.next');
  });

  it('menu bar entries are ignored on macOS', () => {
    expect(resolveKeymap('macos', { 'Mod+O': 'nav.next' }).has('Mod+O')).toBe(false);
    expect(resolveKeymap('windows', { 'Mod+O': 'nav.next' }).get('Mod+O')).toBe('nav.next');
  });

  it('defaults are unchanged', () => {
    const board = [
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
    const undo = [
      ['Mod+Z', 'edit.undo'],
      ['Shift+Mod+Z', 'edit.redo'],
    ];
    const file = [
      ['Mod+S', 'file.save'],
      ['Mod+Y', 'edit.redo'],
      ['Mod+O', 'file.open'],
      ['Shift+Mod+S', 'file.saveAs'],
      ['Mod+N', 'file.new19'],
    ];
    expect([...defaultKeymap(null)]).toEqual(board);
    expect([...defaultKeymap('macos')]).toEqual([...board, ...undo]);
    expect([...defaultKeymap('windows')]).toEqual([...board, ...undo, ...file]);
  });
});

describe('the menu bar', () => {
  it('menu bar chords match menu.rs', () => {
    const source = readFileSync(resolve(__dirname, '../../src-tauri/src/platform/menu.rs'), 'utf8');
    const order = ['Shift', 'Alt', 'Mod', 'Ctrl'];
    const chords = [...source.matchAll(/\.accelerator\("([^"]+)"\)/g)].map(([, accelerator]) => {
      const parts = accelerator.split('+').map((p) => (p === 'CmdOrCtrl' ? 'Mod' : p));
      const key = parts.pop()!;
      return [...parts.sort((a, b) => order.indexOf(a) - order.indexOf(b)), key].join('+');
    });
    expect(new Set(chords)).toEqual(new Set([...MENU_BAR_CHORDS, 'Mod+Q']));
  });
});
