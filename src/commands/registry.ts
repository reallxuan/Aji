import type { EngineStore } from '../engine/engineStore';
import type { ActionContext } from '../game/actions';
import type { FrameNavigate } from '../game/useFrameNavigate';
import type { OsKind } from '../transport/generated/OsKind';
import { BUILTINS } from './builtins';

const ids = [
  'edit.undo',
  'edit.redo',
  'edit.tryout',
  'edit.deleteFrom',
  'nav.previousSibling',
  'nav.nextSibling',
  'nav.mainLine',
  'nav.escape',
  'file.save',
  'file.saveBranch',
  'file.saveClean',
  'view.rotateCw',
  'view.rotateCcw',
  'view.flipH',
  'view.flipV',
  'view.resetOrientation',
  'view.moveNumbers',
  'replay.toggle',
  'nav.previous',
  'nav.next',
  'nav.first',
  'nav.last',
  'nav.pageBack',
  'nav.pageForward',
  'file.open',
  'file.saveAs',
  'file.new19',
  'analysis.toggle',
  'analysis.game',
  'analysis.stopGame',
  'analysis.clearPosition',
  'analysis.clearGame',
  'analysis.playBest',
  'scoring.start',
  'estimate.toggle',
  'candidates.toggleHidden',
  'candidates.peek',
  'engine.profile.next',
  'engine.profile.previous',
  'help.shortcuts',
] as const;
export type CommandId = (typeof ids)[number];
/** Every command, in the registry's order (the shortcut editor's order inside a group). */
export const COMMAND_IDS: readonly CommandId[] = ids;
const knownIds = new Set<string>(ids);

export type Phase = 'down' | 'up';

/** What a command acts on: what the old key hooks took from their providers. */
export type CommandContext = {
  actions: ActionContext;
  engine: EngineStore;
  /** Navigation at most once per animation frame, the latest target winning. */
  go: FrameNavigate;
  os: OsKind | null;
};

/**
 * One thing the interface can do, whatever runs it: a key, a button, or a touch control (P2 M1
 * design 5.11). A `press` command ignores `up`; a `hold` command lasts from `down` to `up`.
 */
export interface Command {
  id: CommandId;
  labelKey: string;
  kind: 'press' | 'hold';
  /** Whether a held key's repeats run it again. */
  repeats: boolean;
  /** `main` commands rest while the wizard, settings or About fill the side. */
  scope: 'main' | 'always';
  run(ctx: CommandContext, phase: Phase): void;
}

export const COMMANDS: ReadonlyMap<CommandId, Command> = new Map(BUILTINS.map((c) => [c.id, c]));

export function isCommandId(id: string): id is CommandId {
  return knownIds.has(id);
}

/** The context the key dispatcher last registered, for `runCommand`. */
let current: CommandContext | null = null;

export function setCommandContext(ctx: CommandContext | null) {
  current = ctx;
}

/** Runs a command from outside React's providers (touch controls); nothing before the app is up. */
export function runCommand(id: CommandId, phase: Phase = 'down'): void {
  const command = COMMANDS.get(id);
  if (!command || !current) return;
  if (command.kind === 'press' && phase === 'up') return;
  command.run(current, phase);
}
