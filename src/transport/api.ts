import type { FollowState } from './generated/FollowState';
import type { SyncWindow } from './generated/SyncWindow';
import type { ActiveSummary } from './generated/ActiveSummary';
import type { AnalysisUpdate } from './generated/AnalysisUpdate';
import type { AppInfo } from './generated/AppInfo';
import type { Backend } from './generated/Backend';
import type { BackendRecommendation } from './generated/BackendRecommendation';
import type { CacheScope } from './generated/CacheScope';
import type { ExportOptions } from './generated/ExportOptions';
import type { CacheStats } from './generated/CacheStats';
import type { ConsoleLine } from './generated/ConsoleLine';
import type { EngineVersionChoice } from './generated/EngineVersionChoice';
import type { HardwareReport } from './generated/HardwareReport';
import type { ImportedNetwork } from './generated/ImportedNetwork';
import type { JobOptions } from './generated/JobOptions';
import type { JobSnapshot } from './generated/JobSnapshot';
import type { LicenceInfo } from './generated/LicenceInfo';
import type { LiveGame } from './generated/LiveGame';
import type { LiveHistoryGame } from './generated/LiveHistoryGame';
import type { LivePlayer } from './generated/LivePlayer';
import type { NetworkList } from './generated/NetworkList';
import type { PickPurpose } from './generated/PickPurpose';
import type { ProfileSummary } from './generated/ProfileSummary';
import type { EngineState } from './generated/EngineState';
import type { PositionKey } from './generated/PositionKey';
import type { AnalysisRules } from './generated/AnalysisRules';
import type { GameSnapshot } from './generated/GameSnapshot';
import type { GameTree } from './generated/GameTree';
import type { SessionEdit } from './generated/SessionEdit';
import type { GameWarning } from './generated/GameWarning';
import type { Move } from './generated/Move';
import type { NavTarget } from './generated/NavTarget';
import type { Preview } from './generated/Preview';
import type { Rejection } from './generated/Rejection';
import type { Request } from './generated/Request';
import type { Response } from './generated/Response';
import type { RunningEngine } from './generated/RunningEngine';
import type { ScoreMode } from './generated/ScoreMode';
import type { ScoreView } from './generated/ScoreView';
import type { TrendNode } from './generated/TrendNode';
import type { UiSettings } from './generated/UiSettings';
import { TransportError, type Transport } from './transport';

export async function getAppInfo(transport: Transport): Promise<AppInfo> {
  const response = await transport.request({ type: 'appInfo' });
  if (response.type !== 'appInfo') {
    const type = (response as { type?: unknown }).type;
    throw new TransportError('internal', `unexpected response type ${String(type)}`);
  }
  return {
    version: response.version,
    os: response.os,
    arch: response.arch,
    boardSync: response.boardSync,
  };
}

function unexpected(response: { type?: unknown }): TransportError {
  return new TransportError('internal', `unexpected response type ${String(response.type)}`);
}

export interface EngineStatus {
  engine: EngineState;
  position: PositionKey | null;
  analysis: AnalysisUpdate | null;
  /** KataGo refused `position`. */
  rejected: Rejection | null;
  /** What the engine runs, for the engine card. */
  running: RunningEngine | null;
}

export async function getEngineStatus(transport: Transport): Promise<EngineStatus> {
  const response = await transport.request({ type: 'engineStatus' });
  if (response.type !== 'engineStatus') throw unexpected(response);
  const { engine, position, analysis, rejected, running } = response;
  return { engine, position, analysis, rejected, running };
}

async function expectOk(transport: Transport, request: Request): Promise<void> {
  const response = await transport.request(request);
  if (response.type !== 'ok') throw unexpected(response);
}

export const pauseAnalysis = (transport: Transport) =>
  expectOk(transport, { type: 'analysisPause' });
export const resumeAnalysis = (transport: Transport) =>
  expectOk(transport, { type: 'analysisResume' });
/** Searches the current position past its visit limit, by one more limit. */
export const continueAnalysis = (transport: Transport) =>
  expectOk(transport, { type: 'analysisContinue' });
export const restartEngine = (transport: Transport) =>
  expectOk(transport, { type: 'engineRestart' });
export const stopEngine = (transport: Transport) => expectOk(transport, { type: 'engineStop' });

/** Sends `request` and returns the response, which must have type `type`. */
async function expectType<T extends Response['type']>(
  transport: Transport,
  request: Request,
  type: T,
): Promise<Extract<Response, { type: T }>> {
  const response = await transport.request(request);
  if (response.type !== type) throw unexpected(response);
  return response as Extract<Response, { type: T }>;
}

export async function getSettings(transport: Transport): Promise<UiSettings> {
  return (await expectType(transport, { type: 'settingsGet' }, 'settings')).settings;
}

export async function setSettings(transport: Transport, settings: UiSettings): Promise<UiSettings> {
  return (await expectType(transport, { type: 'settingsSet', settings }, 'settings')).settings;
}

export async function detectHardware(
  transport: Transport,
  refresh: boolean,
): Promise<HardwareReport> {
  return (await expectType(transport, { type: 'setupDetect', refresh }, 'setupDetect')).hardware;
}

export async function getBackends(transport: Transport): Promise<BackendRecommendation> {
  return (await expectType(transport, { type: 'setupBackends' }, 'setupBackends')).recommendation;
}

export async function getVersions(
  transport: Transport,
  backend: Backend,
): Promise<EngineVersionChoice[]> {
  return (await expectType(transport, { type: 'setupVersions', backend }, 'setupVersions'))
    .versions;
}

export async function getNetworks(transport: Transport, engine: string): Promise<NetworkList> {
  return (await expectType(transport, { type: 'setupNetworks', engine }, 'setupNetworks')).networks;
}

export async function getLicences(
  transport: Transport,
  engine: string,
): Promise<{ licences: LicenceInfo[]; accepted: string[] }> {
  const { licences, accepted } = await expectType(
    transport,
    { type: 'setupLicences', engine },
    'setupLicences',
  );
  return { licences, accepted };
}

/** Installs an engine set. The wizard installs without the benchmark; settings asks for it. */
export const startInstall = (
  transport: Transport,
  engine: string,
  network: string,
  acceptLicences: string[],
  { benchmark = false }: { benchmark?: boolean } = {},
) => expectOk(transport, { type: 'setupInstall', engine, network, acceptLicences, benchmark });

export const cancelInstall = (transport: Transport) => expectOk(transport, { type: 'setupCancel' });

export async function getInstallStatus(transport: Transport): Promise<JobSnapshot | null> {
  return (await expectType(transport, { type: 'setupStatus' }, 'setupStatus')).job;
}

/** Opens the native file dialog; `null` when the user cancels it. */
export async function importNetwork(transport: Transport): Promise<ImportedNetwork | null> {
  return (await expectType(transport, { type: 'setupImportNetwork' }, 'setupImportNetwork'))
    .network;
}

export async function getInstalled(
  transport: Transport,
): Promise<{ active: ActiveSummary | null; unusedBytes: number }> {
  const { active, unusedBytes } = await expectType(
    transport,
    { type: 'setupInstalled' },
    'setupInstalled',
  );
  return { active, unusedBytes };
}

/** Deletes what the active engine does not use; the bytes freed. */
export async function removeUnused(transport: Transport): Promise<number> {
  return (await expectType(transport, { type: 'setupRemoveUnused' }, 'setupRemoved')).freedBytes;
}

/** The game after a `game*` request, and what opening its file reported. */
export interface GameReply {
  snapshot: GameSnapshot;
  warnings: GameWarning[];
}

async function gameReply(transport: Transport, request: Request): Promise<GameReply> {
  const { snapshot, warnings } = await expectType(transport, request, 'game');
  return { snapshot, warnings };
}

export const newGame = (transport: Transport, size: number, expectedRevision: number) =>
  gameReply(transport, { type: 'gameNew', size, expectedRevision });

/** `bytes` is the file, base64-encoded. */
export const openGame = (
  transport: Transport,
  name: string,
  bytes: string,
  expectedRevision: number,
  atEnd = false,
) => gameReply(transport, { type: 'gameOpen', name, bytes, atEnd, expectedRevision });

export const navigateGame = (transport: Transport, to: NavTarget) =>
  gameReply(transport, { type: 'gameNavigate', to });

export const editGame = (transport: Transport, edit: SessionEdit) =>
  gameReply(transport, { type: 'gameEdit', edit });

export const undoGame = (transport: Transport) => gameReply(transport, { type: 'gameUndo' });
export const redoGame = (transport: Transport) => gameReply(transport, { type: 'gameRedo' });

export async function getGameTree(transport: Transport): Promise<GameTree> {
  const { revision, nodes } = await expectType(transport, { type: 'gameTree' }, 'gameTree');
  return { revision, nodes };
}

/** `null` goes back to the file's reading. */
export const setGameRules = (transport: Transport, rules: AnalysisRules | null) =>
  editGame(transport, { kind: 'setRules', rules });

export const getGameSnapshot = (transport: Transport) =>
  gameReply(transport, { type: 'gameSnapshot' });

export async function previewGame(transport: Transport, moves: Move[]): Promise<Preview> {
  return (await expectType(transport, { type: 'gamePreview', moves }, 'gamePreview')).preview;
}

export const exportGame = (transport: Transport, options: ExportOptions) =>
  expectType(transport, { type: 'gameExport', options }, 'gameExport');

export const markSaved = (
  transport: Transport,
  gameRevision: number,
  editId: number,
  utf8: boolean,
) => gameReply(transport, { type: 'gameSaved', gameRevision, editId, utf8 });

/** One entry per main-line node, with the engine's cached result where it has one. */
export async function getTrend(
  transport: Transport,
): Promise<{ revision: number; nodes: TrendNode[] }> {
  const { revision, nodes } = await expectType(transport, { type: 'gameTrend' }, 'trend');
  return { revision, nodes };
}

export const startJob = (transport: Transport, options: JobOptions) =>
  expectOk(transport, { type: 'jobStart', options });

export const stopJob = (transport: Transport) => expectOk(transport, { type: 'jobStop' });

export const clearCache = (transport: Transport, scope: CacheScope) =>
  expectOk(transport, { type: 'cacheClear', scope });

export async function getCacheStats(transport: Transport): Promise<CacheStats> {
  const r = await expectType(transport, { type: 'cacheStats' }, 'cacheStats');
  return {
    usedBytes: r.usedBytes,
    capBytes: r.capBytes,
    persistent: r.persistent,
    reason: r.reason,
  };
}

/** KataGo's estimate, or the final count with `dead` removed, for the position on the board. */
export async function scoreGame(transport: Transport, mode: ScoreMode): Promise<ScoreView> {
  const r = await expectType(transport, { type: 'gameScore', mode }, 'score');
  const { black, white, komi, margin, owners, openByOwnership, suggestedDead } = r;
  return { black, white, komi, margin, owners, openByOwnership, suggestedDead };
}

// --- Engine profiles and the console (P2 M4) ---------------------------------------------------

export interface Profiles {
  profiles: ProfileSummary[];
  /** `devEngine` in settings.json decides what runs: no profile can be switched to. */
  devOverride: boolean;
}

export async function getProfiles(transport: Transport): Promise<Profiles> {
  const { profiles, devOverride } = await expectType(
    transport,
    { type: 'engineProfiles' },
    'engineProfiles',
  );
  return { profiles, devOverride };
}

/** Stops a whole-game job, then runs the profile `id`. */
export const switchProfile = (transport: Transport, id: string) =>
  expectOk(transport, { type: 'engineProfileSwitch', id });
/** An empty name goes back to the default. */
export const renameProfile = (transport: Transport, id: string, name: string) =>
  expectOk(transport, { type: 'engineProfileRename', id, name });
export const removeProfile = (transport: Transport, id: string) =>
  expectOk(transport, { type: 'engineProfileRemove', id });

export interface OwnFiles {
  katago: string;
  model: string;
  config: string;
  name?: string;
}

/** Checks and adds one's own KataGo files as the current profile; the list after. */
export async function addOwnProfile(transport: Transport, files: OwnFiles): Promise<Profiles> {
  const { profiles, devOverride } = await expectType(
    transport,
    { type: 'engineProfileAddOwn', ...files },
    'engineProfiles',
  );
  return { profiles, devOverride };
}

/** Opens a file dialog on the engine machine; its path there, or `null` when cancelled. */
export async function pickFile(transport: Transport, purpose: PickPurpose): Promise<string | null> {
  return (await expectType(transport, { type: 'setupPickFile', purpose }, 'setupPickFile')).path;
}

/** A console opened or closed: KataGo's protocol lines are kept only while one is open. */
export const openConsole = (transport: Transport, open: boolean) =>
  expectOk(transport, { type: 'engineConsoleOpen', open });

export async function getConsoleLines(transport: Transport, after: number): Promise<ConsoleLine[]> {
  return (await expectType(transport, { type: 'engineConsoleLines', after }, 'engineConsoleLines'))
    .lines;
}

/** Sends a console query; the id its replies carry. */
export async function sendConsole(transport: Transport, query: string): Promise<string> {
  return (await expectType(transport, { type: 'engineConsoleSend', query }, 'engineConsoleSent'))
    .id;
}

// --- Live professional games -----------------------------------------------------------------

/**
 * One page of live rooms, newest first. A page after the first holds older broadcasts.
 */
export async function getLiveList(
  transport: Transport,
  page = 1,
): Promise<{ games: LiveGame[]; more: boolean }> {
  const { games, more } = await expectType(transport, { type: 'liveList', page }, 'liveList');
  return { games, more };
}

/** Opens a live room; a live or upcoming one is then followed. `note` goes into the root comment. */
export const openLiveGame = (
  transport: Transport,
  id: string,
  expectedRevision?: number,
  note?: string,
) => gameReply(transport, { type: 'liveOpen', id, expectedRevision, note });

/** Stops following the source, keeping the game; also closes the line of a follow that ended. */
export const followStop = (transport: Transport) => expectOk(transport, { type: 'followStop' });

/** Tells the backend whether the interface is visible, which sets how often it fetches. */
export const followVisible = (transport: Transport, visible: boolean) =>
  expectOk(transport, { type: 'followVisible', visible });

/** The Fox windows that can be synced. */
export async function getSyncWindows(transport: Transport): Promise<SyncWindow[]> {
  return (await expectType(transport, { type: 'syncWindows' }, 'syncWindows')).windows;
}

/** Opens the game in a Fox window and follows it. `note` goes into the root comment. */
export const syncStart = (
  transport: Transport,
  window: string,
  expectedRevision?: number,
  note?: string,
) => gameReply(transport, { type: 'syncStart', window, expectedRevision, note });

/** Keeps the followed Fox window behind the others; `always` from now on. */
export const syncKeepBehind = (transport: Transport, always: boolean) =>
  expectOk(transport, { type: 'syncKeepBehind', always });

/** Opens the new game the followed Fox window shows. */
export const syncReopen = (transport: Transport, expectedRevision?: number) =>
  gameReply(transport, { type: 'syncReopen', expectedRevision });

export async function getFollowState(transport: Transport): Promise<FollowState | null> {
  return (await expectType(transport, { type: 'followState' }, 'followState')).state;
}

/** The players whose name starts with `name` in Yike's public player database. */
export async function searchLivePlayers(transport: Transport, name: string): Promise<LivePlayer[]> {
  return (await expectType(transport, { type: 'liveSearchPlayers', name }, 'livePlayers')).players;
}

/** One offset-addressed page of a player's archived games, newest first. */
export async function getLiveHistory(
  transport: Transport,
  pid: string,
  start: number,
): Promise<{ total: number; games: LiveHistoryGame[]; more: boolean }> {
  const { total, games, more } = await expectType(
    transport,
    { type: 'livePlayerGames', pid, start },
    'liveHistory',
  );
  return { total, games, more };
}

export const openLiveHistory = (transport: Transport, gid: string, expectedRevision?: number) =>
  gameReply(transport, { type: 'liveHistoryOpen', gid, expectedRevision });
