import { create } from 'zustand';
import { getLiveHistory, getLiveList, searchLivePlayers } from '../transport/api';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import type { LivePlayer } from '../transport/generated/LivePlayer';
import { toTransportError, type Transport } from '../transport/transport';
import { OPEN_FILTER, type ArchiveFilter } from './archiveFilter';

export type LiveSide = 'live' | 'history';
export type Opened = { id: string; gameRevision: number };

export interface LiveState {
  side: LiveSide;
  /** The latest page 1. */
  firstPage: LiveGame[];
  /** Rows from pages 2 and later, loaded by "load older". */
  older: LiveGame[];
  /** The highest page loaded, 1-based. */
  page: number;
  more: boolean;
  /** A list has arrived this session. */
  loaded: boolean;
  listBusy: boolean;
  /** A manual refresh is in flight; the 刷新 button waits for it. */
  manualBusy: boolean;
  olderBusy: boolean;
  /** A TransportError code; the view translates it as `errors.<code>`. */
  listError: string | null;
  /** Consecutive automatic-refresh failures. */
  failures: number;
  name: string;
  players: LivePlayer[];
  player: LivePlayer | null;
  searched: boolean;
  searching: boolean;
  /** The shown player's games so far, in the source's order. */
  history: LiveHistoryGame[];
  historyTotal: number;
  /** The shown player's whole list has been fetched. */
  historyComplete: boolean;
  /** The archive loop runs for the shown player. */
  historyBusy: boolean;
  historyError: string | null;
  archiveFilter: ArchiveFilter;
  openedLive: Opened | null;
  openedHistory: Opened | null;
}

const initialState = (): LiveState => ({
  side: 'live',
  firstPage: [],
  older: [],
  page: 1,
  more: false,
  loaded: false,
  listBusy: false,
  manualBusy: false,
  olderBusy: false,
  listError: null,
  failures: 0,
  name: '',
  players: [],
  player: null,
  searched: false,
  searching: false,
  history: [],
  historyTotal: 0,
  historyComplete: false,
  historyBusy: false,
  historyError: null,
  archiveFilter: OPEN_FILTER,
  openedLive: null,
  openedHistory: null,
});

/**
 * The live games panel's state. Actions read and write through `getState`/`setState`, so a
 * response that arrives after the panel has unmounted still lands.
 */
export const useLiveStore = create<LiveState>()(initialState);

export const LIVE_REFRESH_MS = 10_000;
export const LIVE_BACKOFF_MAX_MS = 120_000;

/** The wait before the next automatic refresh after `failures` consecutive failures. */
export function refreshDelay(failures: number): number {
  return Math.min(LIVE_REFRESH_MS * 2 ** failures, LIVE_BACKOFF_MAX_MS);
}

/** A page can repeat an entry when the source's list shifts; keep the first copy of each id. */
function appendUnique<T extends { id: string }>(current: T[], next: T[]): T[] {
  const seen = new Set(current.map((item) => item.id));
  return [...current, ...next.filter((item) => !seen.has(item.id))];
}

/** The latest page 1, then the older rows it does not already show. */
export function liveRows(s: Pick<LiveState, 'firstPage' | 'older'>): LiveGame[] {
  return appendUnique(s.firstPage, s.older);
}

export function hasLiveGame(s: Pick<LiveState, 'firstPage' | 'older'>): boolean {
  return liveRows(s).some((game) => game.status === 'live');
}

const set = useLiveStore.setState;
const get = useLiveStore.getState;

// Bumped whenever a manual refresh starts or resets the list. A response that began under an
// older value describes a list that no longer exists, so it is dropped when it lands.
let generation = 0;

/**
 * Fetch page 1. An automatic refresh keeps the older rows and counts failures for the backoff; it
 * returns at once while any list request is in flight. A manual refresh is never skipped: it drops
 * the older rows, goes back to page 1, and discards every response that started before it.
 */
export async function refreshLive(transport: Transport, mode: 'auto' | 'manual'): Promise<void> {
  const manual = mode === 'manual';
  if (!manual && (get().listBusy || get().olderBusy)) return;
  if (manual) generation += 1;
  const mine = generation;
  set({ listBusy: true, ...(manual ? { manualBusy: true, listError: null } : {}) });
  try {
    const list = await getLiveList(transport, 1);
    if (mine !== generation) return;
    // Load-older requests that started before this reply would append to a list it replaces.
    if (manual) generation += 1;
    set((s) => ({
      firstPage: list.games,
      older: manual ? [] : s.older,
      page: manual ? 1 : s.page,
      more: !manual && s.page > 1 ? s.more : list.more,
      loaded: true,
      listError: null,
      failures: 0,
      listBusy: false,
      manualBusy: false,
    }));
  } catch (failure) {
    if (mine !== generation) return;
    set((s) => ({
      listError: toTransportError(failure).code,
      failures: manual ? s.failures : s.failures + 1,
      listBusy: false,
      manualBusy: false,
    }));
  }
}

export async function loadOlderLive(transport: Transport): Promise<void> {
  if (get().olderBusy) return;
  const mine = generation;
  const next = get().page + 1;
  set({ olderBusy: true, listError: null });
  try {
    const list = await getLiveList(transport, next);
    if (mine !== generation) return;
    set((s) => ({
      older: appendUnique(s.older, list.games),
      more: list.more,
      page: next,
    }));
  } catch (failure) {
    if (mine === generation) set({ listError: toTransportError(failure).code });
  } finally {
    set({ olderBusy: false });
  }
}

/** One player's game list as far as it has been fetched. */
interface Archive {
  games: LiveHistoryGame[];
  total: number;
  /** The `start` of the next page to ask for. */
  nextStart: number;
  complete: boolean;
}

// Every player's list fetched this run, by player id.
const archives = new Map<string, Archive>();

// Bumped by every player search, so an older search's late answer and its end are ignored.
let searchGeneration = 0;

// Bumped whenever the shown player changes. A loop that began under an older value stops after its
// current request; that answer still goes into its player's archive, never into the shown list.
let historyGeneration = 0;

const noGames = { history: [], historyTotal: 0, historyComplete: false, historyBusy: false };

function showArchive(entry: Archive) {
  set({ history: entry.games, historyTotal: entry.total, historyComplete: entry.complete });
}

/**
 * Fetch the rest of `who`'s list, one page at a time, showing each page as it lands. A page is
 * applied only while its `start` is still the archive's next offset, so a second loop for the same
 * player never skips or repeats a page. Loading stops at the end of the list, on an empty page, or
 * on a page that brings nothing new, so a source that never says "no more" cannot loop. The last
 * two only pause it: the list stays incomplete, and retrying or choosing the player again resumes.
 */
async function loadArchive(transport: Transport, who: LivePlayer): Promise<void> {
  const mine = ++historyGeneration;
  let entry = archives.get(who.pid);
  if (!entry) {
    entry = { games: [], total: 0, nextStart: 0, complete: false };
    archives.set(who.pid, entry);
  }
  showArchive(entry);
  set({ historyError: null, historyBusy: !entry.complete });
  while (!entry.complete) {
    const start = entry.nextStart;
    let page: Awaited<ReturnType<typeof getLiveHistory>>;
    try {
      page = await getLiveHistory(transport, who.pid, start);
    } catch (failure) {
      if (mine === historyGeneration)
        set({ historyError: toTransportError(failure).code, historyBusy: false });
      return;
    }
    let stalled = false;
    if (start === entry.nextStart) {
      const before = entry.games.length;
      entry.games = appendUnique(entry.games, page.games);
      entry.total = page.total;
      entry.nextStart = start + page.games.length;
      if (!page.more) entry.complete = true;
      else stalled = page.games.length === 0 || entry.games.length === before;
    }
    if (mine !== historyGeneration) return;
    showArchive(entry);
    if (stalled) break;
  }
  set({ historyBusy: false });
}

/** Search players by name; a single hit is chosen at once and its games load. */
export async function searchPlayers(transport: Transport, name: string): Promise<void> {
  const query = name.trim();
  if (!query) return;
  const mine = ++searchGeneration;
  historyGeneration += 1;
  set({
    searching: true,
    searched: true,
    historyError: null,
    players: [],
    player: null,
    ...noGames,
  });
  try {
    const found = await searchLivePlayers(transport, query);
    if (mine !== searchGeneration) return;
    set({ players: found });
    if (found.length === 1) {
      set({ searching: false });
      await choosePlayer(transport, found[0]);
    }
  } catch (failure) {
    if (mine === searchGeneration) set({ historyError: toTransportError(failure).code });
  } finally {
    if (mine === searchGeneration) set({ searching: false });
  }
}

/** Show `who`'s games, fetching what is not held yet. Text and years reset; the order stays. */
export async function choosePlayer(transport: Transport, who: LivePlayer): Promise<void> {
  set((s) => ({
    player: who,
    archiveFilter: { ...OPEN_FILTER, order: s.archiveFilter.order },
  }));
  await loadArchive(transport, who);
}

/** Back to the player list: the shown loop stops after its current request. */
export function leavePlayer(): void {
  historyGeneration += 1;
  set({ player: null, historyError: null, ...noGames });
}

/** Carry on fetching the shown player's list from the page that failed. */
export async function retryArchive(transport: Transport): Promise<void> {
  const { player } = get();
  if (player) await loadArchive(transport, player);
}

export function setArchiveFilter(patch: Partial<ArchiveFilter>): void {
  set((s) => ({ archiveFilter: { ...s.archiveFilter, ...patch } }));
}

/** Tests only. */
export function resetLiveStore(): void {
  generation += 1;
  historyGeneration += 1;
  archives.clear();
  useLiveStore.setState(initialState(), true);
}
