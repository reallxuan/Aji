import { cn } from 'cn';
import { RotateCcwIcon } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from '@/components/ui/dialog';
import { useOs } from '../app/useOs';
import { GROUPS } from '../commands/groups';
import {
  chordOf,
  formatChord,
  MENU_BAR_CHORDS,
  mouseChordOf,
  type Overrides,
  refusal,
  resolveKeymap,
} from '../commands/keymap';
import { bind, differs, restore, restoreTakes, shownChords, unbind } from '../commands/keymapEdits';
import { useKeymapStore } from '../commands/keymapStore';
import { useOverviewStore } from '../commands/overviewStore';
import { COMMANDS, type CommandId } from '../commands/registry';
import { Chord } from '../commands/ShortcutsOverview';
import { useDeviceStore } from '../device/deviceStore';
import { useConsoleSheet } from '../engine/openConsole';
import { isTextEditor } from '../game/busy';

const MODIFIER_KEYS = new Set(['Shift', 'Control', 'Alt', 'Meta']);
const FINE = '(any-pointer: fine)';

/** Whether any pointer is fine (a mouse or a trackpad), kept current as it changes. */
function useFinePointer(): boolean {
  const [fine, setFine] = useState(() => window.matchMedia?.(FINE).matches ?? true);
  useEffect(() => {
    const query = window.matchMedia?.(FINE);
    if (!query) return;
    const onChange = () => setFine(query.matches);
    query.addEventListener?.('change', onChange);
    return () => query.removeEventListener?.('change', onChange);
  }, []);
  return fine;
}

/** A question before a change takes a chord from another command. */
type Ask =
  | { kind: 'bind'; id: CommandId; chord: string; other: CommandId }
  | { kind: 'restore'; id: CommandId; chord: string; other: CommandId };

const inField = (target: EventTarget | null) =>
  target instanceof Element &&
  (isTextEditor(target) || target.closest('input, textarea, select') !== null);

/**
 * 设置 → 快捷键 (M4 shortcuts design 6.3): every command and its chords by group. + records the
 * next key or mouse button pressed, × removes a chord, ↺ restores a row. Changes apply at once,
 * on this device only. Read-only in the narrow arrangement with no fine pointer (a phone).
 */
export function ShortcutsEditor() {
  const { t } = useTranslation();
  const os = useOs();
  const overrides = useDeviceStore((s) => s.settings.keymap);
  const narrow = useConsoleSheet((s) => s.narrow);
  const fine = useFinePointer();
  const readOnly = narrow && !fine;
  const keymap = useMemo(() => resolveKeymap(os, overrides), [os, overrides]);
  const [recording, setRecording] = useState<CommandId | null>(null);
  const [refused, setRefused] = useState<'menuBar' | 'reserved' | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [askAll, setAskAll] = useState(false);
  const section = useRef<HTMLDivElement>(null);
  // A right button recorded keeps the browser's menu shut, which comes after the press.
  const swallowMenu = useRef(false);

  const write = (next: Overrides) => useDeviceStore.getState().update({ keymap: next });
  const name = (id: CommandId) => t(COMMANDS.get(id)?.labelKey ?? id);
  const show = (chord: string) => formatChord(chord, os, t);

  useEffect(() => {
    useKeymapStore.getState().setRecording(recording !== null);
  }, [recording]);
  useEffect(() => () => useKeymapStore.getState().setRecording(false), []);

  useEffect(() => {
    if (!recording) return;
    const take = (chord: string) => {
      setRecording(null);
      const why = refusal(chord, os);
      setRefused(why);
      if (why) return;
      const other = keymap.get(chord);
      if (other === recording) return;
      if (other) setAsk({ kind: 'bind', id: recording, chord, other });
      else write(bind(overrides, os, chord, recording));
    };
    const onKey = (event: KeyboardEvent) => {
      if (inField(event.target) || event.repeat || MODIFIER_KEYS.has(event.key)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.key === 'Escape') setRecording(null);
      else take(chordOf(event, os));
    };
    const onPointer = (event: PointerEvent) => {
      const inside = section.current?.contains(event.target as Node) ?? false;
      const chord = inside && event.pointerType === 'mouse' ? mouseChordOf(event, os) : null;
      if (!chord) {
        setRecording(null);
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      swallowMenu.current = event.button === 2;
      take(chord);
    };
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('pointerdown', onPointer, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('pointerdown', onPointer, true);
    };
  }, [recording, os, keymap, overrides]);

  const restoreRow = (id: CommandId) => {
    const [take] = restoreTakes(overrides, os, id);
    if (take) setAsk({ kind: 'restore', id, chord: take.chord, other: take.from });
    else write(restore(overrides, os, id));
  };
  const answer = (yes: boolean) => {
    if (ask && yes)
      write(
        ask.kind === 'bind'
          ? bind(overrides, os, ask.chord, ask.id)
          : restore(overrides, os, ask.id),
      );
    setAsk(null);
  };

  return (
    <div
      ref={section}
      onContextMenu={(event) => {
        if (!swallowMenu.current) return;
        swallowMenu.current = false;
        event.preventDefault();
      }}
    >
      <p className="mb-2 text-[0.75rem] text-text-muted">
        {t(readOnly ? 'settings.shortcuts.touchOnly' : 'settings.shortcuts.note')}
      </p>
      {refused && (
        <p role="status" className="mb-2 text-[0.75rem] text-engine-error">
          {t(`settings.shortcuts.${refused}`)}
        </p>
      )}
      {GROUPS.map((group) => (
        <div key={group.key} role="group" aria-label={t(`settings.shortcuts.groups.${group.key}`)}>
          <h4 className="mt-3 mb-0.5 text-[0.71875rem] text-text-muted">
            {t(`settings.shortcuts.groups.${group.key}`)}
          </h4>
          <ul>
            {group.ids.map((id) => {
              const chords = shownChords(keymap, os, id);
              const changed = differs(overrides, os, id);
              return (
                <li
                  key={id}
                  aria-label={name(id)}
                  className="flex min-h-[34px] items-center gap-2 border-b border-hairline"
                >
                  <span className="min-w-0 flex-1 truncate text-[0.8125rem]">
                    {name(id)}
                    {changed && (
                      <span
                        role="img"
                        aria-label={t('settings.shortcuts.changed')}
                        className="ml-1.5 inline-block size-1.5 rounded-full bg-amber-500 align-middle"
                      />
                    )}
                  </span>
                  <span className="flex flex-wrap justify-end gap-1">
                    {chords.map((chord) => {
                      const locked = os === 'macos' && MENU_BAR_CHORDS.has(chord);
                      return (
                        <span key={chord} className="inline-flex items-center">
                          <Chord muted={locked}>{show(chord)}</Chord>
                          {!readOnly && !locked && (
                            <button
                              type="button"
                              aria-label={t('settings.shortcuts.remove', { chord: show(chord) })}
                              className="px-0.5 text-[10px] text-text-muted hover:text-text"
                              onClick={() => write(unbind(overrides, os, chord))}
                            >
                              ×
                            </button>
                          )}
                        </span>
                      );
                    })}
                    {chords.length === 0 && recording !== id && (
                      <kbd className="inline-flex h-5 items-center rounded border border-dashed border-hairline px-1.5 font-sans text-[12px] text-text-muted">
                        {t('settings.shortcuts.none')}
                      </kbd>
                    )}
                    {recording === id && (
                      <span className="inline-flex h-5 items-center rounded border border-sky-400 px-1.5 text-[12px] text-sky-600 dark:text-sky-300">
                        {t('settings.shortcuts.recording')}
                      </span>
                    )}
                  </span>
                  {!readOnly && (
                    <button
                      type="button"
                      aria-label={t('settings.shortcuts.add')}
                      title={t('settings.shortcuts.add')}
                      className={cn(
                        'inline-flex size-[22px] items-center justify-center rounded border border-transparent text-text-muted hover:border-hairline',
                        recording === id && 'border-hairline text-text',
                      )}
                      onClick={() => {
                        setRefused(null);
                        setRecording(id);
                      }}
                    >
                      +
                    </button>
                  )}
                  {!readOnly && changed ? (
                    <button
                      type="button"
                      aria-label={t('settings.shortcuts.restore')}
                      title={t('settings.shortcuts.restore')}
                      className="inline-flex w-4 justify-center text-text-muted hover:text-text"
                      onClick={() => restoreRow(id)}
                    >
                      <RotateCcwIcon className="size-3" aria-hidden />
                    </button>
                  ) : (
                    <span className="w-4" aria-hidden />
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      ))}
      <div className="flex flex-wrap gap-2 pt-3">
        <Button variant="outline" size="sm" onClick={() => useOverviewStore.getState().toggle()}>
          {t('settings.shortcuts.viewAll')}
        </Button>
        {!readOnly && (
          <Button variant="outline" size="sm" onClick={() => setAskAll(true)}>
            {t('settings.shortcuts.restoreAll')}
          </Button>
        )}
      </div>

      <Dialog open={ask !== null} onOpenChange={(open) => !open && answer(false)}>
        <DialogContent showCloseButton={false}>
          <DialogTitle>
            {ask &&
              t('settings.shortcuts.taken', { chord: show(ask.chord), other: name(ask.other) })}
          </DialogTitle>
          <DialogDescription>
            {ask &&
              t('settings.shortcuts.takenDetail', { name: name(ask.id), other: name(ask.other) })}
          </DialogDescription>
          <DialogFooter>
            <Button variant="outline" onClick={() => answer(false)}>
              {t('settings.shortcuts.cancel')}
            </Button>
            <Button onClick={() => answer(true)}>
              {ask && t('settings.shortcuts.give', { name: name(ask.id) })}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={askAll} onOpenChange={setAskAll}>
        <DialogContent showCloseButton={false}>
          <DialogTitle>{t('settings.shortcuts.restoreAll')}</DialogTitle>
          <DialogDescription>{t('settings.shortcuts.restoreAllBody')}</DialogDescription>
          <DialogFooter>
            <Button variant="outline" onClick={() => setAskAll(false)}>
              {t('settings.shortcuts.cancel')}
            </Button>
            <Button
              onClick={() => {
                write({});
                setAskAll(false);
              }}
            >
              {t('settings.shortcuts.restoreAll')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
