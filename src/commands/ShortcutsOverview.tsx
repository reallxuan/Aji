import { cn } from 'cn';
import { useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useOs } from '../app/useOs';
import { useDeviceStore } from '../device/deviceStore';
import { useConsoleSheet } from '../engine/openConsole';
import { GROUPS } from './groups';
import { chordOf, formatChord, resolveKeymap } from './keymap';
import { shownChords } from './keymapEdits';
import { COMMANDS } from './registry';
import { useOverviewStore } from './overviewStore';

/** A chord as a small key. */
export function Chord({ children, muted = false }: { children: string; muted?: boolean }) {
  return (
    <kbd
      className={cn(
        'inline-flex h-5 min-w-5 items-center justify-center rounded border border-hairline bg-ground px-1.5 font-sans text-[12px] leading-none',
        muted ? 'text-text-muted' : 'text-text',
      )}
    >
      {children}
    </kbd>
  );
}

/**
 * 快捷键一览 (M4 shortcuts design 6.6): every bound command and its chords, by group, over the
 * window, or as a sheet in the narrow arrangement. Esc or a click closes it; Esc does nothing else.
 */
export function ShortcutsOverview() {
  const { t } = useTranslation();
  const open = useOverviewStore((s) => s.open);
  const narrow = useConsoleSheet((s) => s.narrow);
  const os = useOs();
  const overrides = useDeviceStore((s) => s.settings.keymap);
  const groups = useMemo(() => {
    const keymap = resolveKeymap(os, overrides);
    return GROUPS.map(({ key, ids }) => ({
      key,
      rows: ids.flatMap((id) => {
        const chords = shownChords(keymap, os, id);
        const command = COMMANDS.get(id);
        return chords.length && command
          ? [{ id, label: t(command.labelKey), chords: chords.map((c) => formatChord(c, os, t)) }]
          : [];
      }),
    })).filter((group) => group.rows.length > 0);
  }, [os, overrides, t]);

  useEffect(() => {
    if (!open) return;
    const keymap = resolveKeymap(os, overrides);
    // Before the key dispatcher: Esc closes the overview and nothing else. Opened from a menu,
    // it covers the board, so other keys must not act unseen behind it; only its own key passes,
    // to close it.
    const onKey = (event: KeyboardEvent) => {
      const escape = event.key === 'Escape';
      if (!escape) {
        if (useOverviewStore.getState().held) return;
        if (keymap.get(chordOf(event, os)) === 'help.shortcuts') return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      if (escape) useOverviewStore.getState().hide();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [open, os, overrides]);

  if (!open) return null;
  const hide = () => useOverviewStore.getState().hide();
  return (
    <div
      role="dialog"
      aria-label={t('shortcuts.overview.title')}
      className={cn(
        'fixed inset-0 z-50 flex bg-black/30',
        narrow ? 'flex-col justify-end' : 'items-center justify-center p-6',
      )}
      onClick={hide}
    >
      <div
        className={cn(
          'overflow-y-auto border-hairline bg-panel text-text shadow-lg',
          narrow
            ? 'max-h-[78%] rounded-t-xl border-t px-4 pt-3 pb-6'
            : 'max-h-full w-full max-w-[760px] rounded-xl border px-6 py-5',
        )}
      >
        <h2 className="text-[15px] font-semibold">{t('shortcuts.overview.title')}</h2>
        <p className="mt-0.5 text-[12px] text-text-muted">{t('shortcuts.overview.hint')}</p>
        <div className={cn('mt-4 gap-x-8 gap-y-4', narrow ? 'flex flex-col' : 'columns-2')}>
          {groups.map((group) => (
            <div
              key={group.key}
              role="group"
              aria-label={t(`settings.shortcuts.groups.${group.key}`)}
              className="mb-4 break-inside-avoid"
            >
              <h3 className="mb-1 text-[11px] font-medium text-text-muted">
                {t(`settings.shortcuts.groups.${group.key}`)}
              </h3>
              <ul>
                {group.rows.map((row) => (
                  <li key={row.id} className="flex items-center justify-between gap-3 py-0.5">
                    <span className="text-[13px]">{row.label}</span>
                    <span className="flex flex-wrap justify-end gap-1">
                      {row.chords.map((chord) => (
                        <Chord key={chord}>{chord}</Chord>
                      ))}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
