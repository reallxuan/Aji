import { COMMAND_IDS, type CommandId } from './registry';

export type GroupKey = 'nav' | 'analysis' | 'edit' | 'view' | 'file' | 'engine' | 'help';

const ORDER: readonly GroupKey[] = ['nav', 'analysis', 'edit', 'view', 'file', 'engine', 'help'];

/** A command's group, by its id's prefix (M4 shortcuts design 6.3). */
function groupOf(id: CommandId): GroupKey {
  const prefix = id.slice(0, id.indexOf('.'));
  if (prefix === 'candidates' || prefix === 'estimate' || prefix === 'scoring') return 'analysis';
  if (prefix === 'replay') return 'view';
  return prefix as GroupKey;
}

/** The commands by group, as the editor and the overview list them, each in registry order. */
export const GROUPS: ReadonlyArray<{ key: GroupKey; ids: CommandId[] }> = ORDER.map((key) => ({
  key,
  ids: COMMAND_IDS.filter((id) => groupOf(id) === key),
}));
