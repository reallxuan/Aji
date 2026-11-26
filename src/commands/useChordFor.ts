import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useOs } from '../app/useOs';
import { useDeviceStore } from '../device/deviceStore';
import { formatChord, resolveKeymap } from './keymap';
import { chordsFor } from './keymapEdits';
import type { CommandId } from './registry';

/** The first chord bound to a command on this device, as the system writes it, or `null`. */
export function useChordFor(id: CommandId): string | null {
  const { t } = useTranslation();
  const os = useOs();
  const overrides = useDeviceStore((s) => s.settings.keymap);
  return useMemo(() => {
    const [chord] = chordsFor(resolveKeymap(os, overrides), id);
    return chord === undefined ? null : formatChord(chord, os, t);
  }, [os, overrides, id, t]);
}
