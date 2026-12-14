import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';

export type ArchiveOrder = 'newest' | 'oldest';

/** How the owner narrows and orders a player's archive. A `null` year is an open end (全部). */
export interface ArchiveFilter {
  text: string;
  from: number | null;
  to: number | null;
  order: ArchiveOrder;
}

export const OPEN_FILTER: ArchiveFilter = { text: '', from: null, to: null, order: 'newest' };

/** The year of a game: the first four characters of its date when they are digits. */
export function gameYear(game: LiveHistoryGame): number | null {
  const head = game.date.slice(0, 4);
  return /^\d{4}$/.test(head) ? Number(head) : null;
}

/** The distinct years in `games`, newest first. */
export function archiveYears(games: LiveHistoryGame[]): number[] {
  const years = new Set<number>();
  for (const game of games) {
    const year = gameYear(game);
    if (year !== null) years.add(year);
  }
  return [...years].sort((a, b) => b - a);
}

/** Whether the filter hides anything: the order alone narrows nothing. */
export function isFiltering(filter: ArchiveFilter): boolean {
  return filter.text.trim() !== '' || filter.from !== null || filter.to !== null;
}

/**
 * The games that pass the filter, in the filter's order. The sort is stable, so games of the same
 * date keep the source's order; undated games come last either way.
 */
export function filterArchive(games: LiveHistoryGame[], filter: ArchiveFilter): LiveHistoryGame[] {
  const text = filter.text.trim().toLowerCase();
  const ends = [filter.from, filter.to];
  const low = ends[0] !== null && ends[1] !== null ? Math.min(ends[0], ends[1]) : ends[0];
  const high = ends[0] !== null && ends[1] !== null ? Math.max(ends[0], ends[1]) : ends[1];
  const narrowed = low !== null || high !== null;

  const kept = games.filter((game) => {
    if (
      text &&
      ![game.event, game.black, game.white].some((field) => field.toLowerCase().includes(text))
    )
      return false;
    if (!narrowed) return true;
    const year = gameYear(game);
    if (year === null) return false;
    return (low === null || year >= low) && (high === null || year <= high);
  });

  const sign = filter.order === 'newest' ? -1 : 1;
  return kept.sort((a, b) => {
    const da = gameYear(a) === null ? null : a.date;
    const db = gameYear(b) === null ? null : b.date;
    if (da === null || db === null) return da === db ? 0 : da === null ? 1 : -1;
    return da === db ? 0 : da < db ? -sign : sign;
  });
}
