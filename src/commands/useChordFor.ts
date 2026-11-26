import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useOs } from '../app/useOs';
import { useDeviceStore } from '../device/deviceStore';
import { formatChord, resolveKeymap } from './keymap';
import { shownChords } from './keymapEdits';
import type { CommandId } from './registry';

/**
 * The first chord that runs a command on this device (the menu bar's on macOS included), as the
 * system writes it, or `null` (M4 shortcuts design 6.7).
 */
export function useChordFor(id: CommandId): string | null {
  const { t } = useTranslation();
  const os = useOs();
  const overrides = useDeviceStore((s) => s.settings.keymap);
  return useMemo(() => {
    const [chord] = shownChords(resolveKeymap(os, overrides), os, id);
    return chord === undefined ? null : formatChord(chord, os, t);
  }, [os, overrides, id, t]);
}
