import { create } from 'zustand';
import { getLiveHistory, getLiveList, searchLivePlayers } from '../transport/api';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import type { LivePlayer } from '../transport/generated/LivePlayer';
import { toTransportError, type Transport } from '../transport/transport';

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
  history: LiveHistoryGame[];
  historyTotal: number;
  historyMore: boolean;
  historyBusy: boolean;
  historyError: string | null;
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
  historyMore: false,
  historyBusy: false,
  historyError: null,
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

async function loadGames(transport: Transport, who: LivePlayer, start: number, append: boolean) {
  set({ historyBusy: true, historyError: null });
  try {
    const result = await getLiveHistory(transport, who.pid, start);
    set((s) => ({
      history: append ? appendUnique(s.history, result.games) : result.games,
      historyTotal: result.total,
      historyMore: result.more,
    }));
  } catch (failure) {
    set({ historyError: toTransportError(failure).code });
  } finally {
    set({ historyBusy: false });
  }
}

const clearGames = { history: [], historyTotal: 0, historyMore: false };

/** Search players by name; a single hit is chosen at once and its games load. */
export async function searchPlayers(transport: Transport, name: string): Promise<void> {
  const query = name.trim();
  if (!query) return;
  set({
    searching: true,
    searched: true,
    historyError: null,
    players: [],
    player: null,
    ...clearGames,
  });
  try {
    const found = await searchLivePlayers(transport, query);
    set({ players: found });
    if (found.length === 1) {
      set({ player: found[0] });
      await loadGames(transport, found[0], 0, false);
    }
  } catch (failure) {
    set({ historyError: toTransportError(failure).code });
  } finally {
    set({ searching: false });
  }
}

export async function choosePlayer(transport: Transport, who: LivePlayer): Promise<void> {
  set({ player: who, ...clearGames });
  await loadGames(transport, who, 0, false);
}

export async function loadMoreHistory(transport: Transport): Promise<void> {
  const { player, history, historyBusy } = get();
  if (!player || historyBusy) return;
  await loadGames(transport, player, history.length, true);
}

/** Tests only. */
export function resetLiveStore(): void {
  generation += 1;
  useLiveStore.setState(initialState(), true);
}
