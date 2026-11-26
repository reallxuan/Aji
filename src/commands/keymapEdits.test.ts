import { describe, expect, it } from 'vitest';
import { resolveKeymap } from './keymap';
import { bind, chordsFor, differs, owner, restore, restoreTakes, unbind } from './keymapEdits';

const os = 'windows' as const;

describe('keymap edits', () => {
  it('binding a taken chord moves it', () => {
    const overrides = bind({}, os, 'N', 'edit.tryout');
    expect(overrides).toEqual({ N: 'edit.tryout' });
    const keymap = resolveKeymap(os, overrides);
    expect(owner(keymap, 'N')).toBe('edit.tryout');
    expect(chordsFor(keymap, 'edit.tryout')).toEqual(['V', 'N']);
    expect(chordsFor(keymap, 'view.moveNumbers')).toEqual([]);
  });

  it('unbinding a default stores null and rebinding it clears it', () => {
    const removed = unbind({}, os, 'ArrowUp');
    expect(removed).toEqual({ ArrowUp: null });
    expect(bind(removed, os, 'ArrowUp', 'nav.previous')).toEqual({});
  });

  it('unbinding an added chord drops its entry', () => {
    expect(unbind({ K: 'nav.next' }, os, 'K')).toEqual({});
  });

  it('restore brings back a row and says what it takes', () => {
    const overrides = { ...bind({}, os, 'V', 'view.moveNumbers'), K: 'edit.tryout' };
    expect(restoreTakes(overrides, os, 'edit.tryout')).toEqual([
      { chord: 'V', from: 'view.moveNumbers' },
    ]);
    expect(restore(overrides, os, 'edit.tryout')).toEqual({});
    expect(restoreTakes({}, os, 'edit.tryout')).toEqual([]);
  });

  it('restore keeps other rows', () => {
    const overrides = { ArrowUp: null, K: 'edit.tryout' };
    expect(restore(overrides, os, 'edit.tryout')).toEqual({ ArrowUp: null });
  });

  it('differs compares chord sets', () => {
    expect(differs({ ArrowUp: null }, os, 'nav.previous')).toBe(true);
    expect(differs({}, os, 'nav.previous')).toBe(false);
    expect(differs({ K: 'nav.next' }, os, 'nav.next')).toBe(true);
    expect(differs({ K: 'nav.next' }, os, 'nav.previous')).toBe(false);
  });
});
