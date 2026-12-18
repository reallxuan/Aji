import { useFollowStore } from './followStore';
import { type FormEvent, type ReactNode, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { openLive, openLiveHistory } from '../game/actions';
import { useGameStore } from '../game/gameStore';
import { useActionContext } from '../game/useActionContext';
import { infoInputClass } from '../panel/ResultField';
import type { LiveGame } from '../transport/generated/LiveGame';
import { archiveYears, filterArchive, isFiltering, type ArchiveOrder } from './archiveFilter';
import {
  choosePlayer,
  leavePlayer,
  liveRows,
  loadOlderLive,
  refreshLive,
  retryArchive,
  searchPlayers,
  setArchiveFilter,
  useLiveStore,
  type LiveSide,
} from './liveStore';
import { useLiveRefresh } from './useLiveRefresh';

type Status = LiveGame['status'];
type YearEnd = 'from' | 'to';

const FROM: YearEnd = 'from';
const TO: YearEnd = 'to';
const ORDERS: { value: ArchiveOrder; label: string }[] = [
  { value: 'newest', label: 'live.orderNewest' },
  { value: 'oldest', label: 'live.orderOldest' },
];

const LIVE: LiveSide = 'live';
const HISTORY: LiveSide = 'history';
const MANUAL = 'manual';
const GROUPS: Status[] = ['live', 'upcoming', 'finished'];

/** `name (rank)`, or just the name when the source names no rank. */
function withRank(name: string, rank: string): string {
  return rank ? `${name} (${rank})` : name;
}

const rowClass = (current: boolean) =>
  `grid w-full grid-cols-[4.5rem_minmax(0,1fr)_auto] items-center gap-x-2 rounded-sm border-l-2 px-1.5 py-1.5 text-left hover:bg-divider-soft focus-visible:bg-divider-soft focus-visible:outline-none ${
    current ? 'border-engine-error bg-engine-error/10' : 'border-transparent'
  }`;

/**
 * The live professional games panel. The live side lists the current page, grouped by status, and
 * can page back through older broadcasts; the history side searches Yike's public player database
 * and opens one archived game. All of its state is in `useLiveStore`, so it survives the panel
 * being hidden or moved. The signing key and client version are read from Yike's own web client
 * by the backend, so there is nothing for the user to set up here.
 */
export function LivePanel(): ReactNode {
  const { t } = useTranslation();
  const ctx = useActionContext();
  const live = useLiveStore();
  const shownGames = useMemo(
    () => filterArchive(live.history, live.archiveFilter),
    [live.history, live.archiveFilter],
  );
  const years = useMemo(() => archiveYears(live.history), [live.history]);
  const gameRevision = useGameStore((s) => s.snapshot?.gameRevision);
  const { side } = live;

  useLiveRefresh(ctx.transport, side === LIVE);

  const setSide = (next: LiveSide) => useLiveStore.setState({ side: next });
  const errorText = (code: string) => t(`errors.${code}`);

  const open = async (id: string, link?: string) => {
    const opened = await openLive(ctx, id, link);
    if (opened !== null) useLiveStore.setState({ openedLive: { id, gameRevision: opened } });
  };
  const openArchive = async (id: string) => {
    const opened = await openLiveHistory(ctx, id);
    if (opened !== null) useLiveStore.setState({ openedHistory: { id, gameRevision: opened } });
  };
  const search = (event: FormEvent) => {
    event.preventDefault();
    void searchPlayers(ctx.transport, live.name);
  };

  // A follow that ended (finished, another game) no longer marks its room.
  const following = useFollowStore((s) =>
    s.state && s.state.status !== 'finished' && s.state.status !== 'otherGame' ? s.state : null,
  );
  const rows = liveRows(live);
  const isCurrent = (opened: { id: string; gameRevision: number } | null, id: string) =>
    opened !== null && opened.id === id && opened.gameRevision === gameRevision;

  const renderRow = (game: LiveGame) => {
    const current = isCurrent(live.openedLive, game.id);
    const followed = following?.room === game.id;
    return (
      <li key={game.id}>
        <button
          type="button"
          data-live-game={game.id}
          aria-current={current ? 'true' : undefined}
          data-followed={followed ? 'true' : undefined}
          title={game.relayedBy ? t('live.relayedBy', { name: game.relayedBy }) : undefined}
          className={rowClass(current)}
          onClick={() => void open(game.id, game.link)}
        >
          <span className="flex items-center gap-1.5 text-[0.75rem] text-text-muted">
            {(game.status === 'live' || followed) && (
              <>
                <span
                  aria-hidden="true"
                  className="size-1.5 flex-none animate-pulse rounded-full bg-engine-error"
                />
                <span className="text-engine-error">
                  {followed ? t('follow.following') : t('live.liveNow')}
                </span>
              </>
            )}
            {game.status === 'upcoming' && !followed && <span>{game.startTime}</span>}
            {game.status === 'finished' && <span>{game.date}</span>}
          </span>
          <span className="flex min-w-0 flex-col">
            <span className="truncate text-[0.84375rem] font-medium">
              {t('live.versus', { black: game.black, white: game.white })}
            </span>
            <span className="truncate text-[0.75rem] text-text-muted">{game.event}</span>
          </span>
          <span className="text-right text-[0.75rem] text-text-muted">
            {game.status === 'live' && t('live.moves', { count: game.moves })}
            {game.status === 'upcoming' && game.date}
            {game.status === 'finished' && game.result && t('live.result', { result: game.result })}
          </span>
        </button>
      </li>
    );
  };

  const liveSide = (
    <>
      {live.listError && (
        <p
          role={rows.length === 0 ? 'alert' : undefined}
          className={`mt-1 text-[0.8125rem] ${rows.length === 0 ? 'text-engine-error' : 'text-text-muted'}`}
        >
          {errorText(live.listError)}
        </p>
      )}
      {!live.loaded && !live.listError && (
        <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.loading')}</p>
      )}
      {live.loaded && !live.listError && rows.length === 0 && (
        <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.empty')}</p>
      )}
      {GROUPS.map((status) => {
        const group = rows.filter((game) => game.status === status);
        if (group.length === 0) return null;
        return (
          <section key={status} className="mt-1">
            <h5 className="px-1.5 py-1 text-[0.75rem] font-medium text-text-muted">
              {t(`live.group.${status}`, { count: group.length })}
            </h5>
            <ul className="flex flex-col">{group.map(renderRow)}</ul>
          </section>
        );
      })}
      {rows.length > 0 && live.more && (
        <div className="mt-2 flex justify-center">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={live.olderBusy}
            onClick={() => void loadOlderLive(ctx.transport)}
          >
            {t('live.loadOlder')}
          </Button>
        </div>
      )}
    </>
  );

  const filter = live.archiveFilter;
  const progressText = t('live.archiveProgress', {
    loaded: live.history.length,
    total: live.historyTotal,
  });
  const progressPercent =
    live.historyTotal > 0 ? Math.min(100, (live.history.length / live.historyTotal) * 100) : 0;
  const yearSelect = (end: YearEnd) => (
    <select
      aria-label={t(end === FROM ? 'live.yearFrom' : 'live.yearTo')}
      className={infoInputClass}
      value={filter[end] ?? ''}
      onChange={(event) =>
        setArchiveFilter({ [end]: event.target.value === '' ? null : Number(event.target.value) })
      }
    >
      <option value="">{t('live.yearAll')}</option>
      {years.map((year) => (
        <option key={year} value={year}>
          {year}
        </option>
      ))}
    </select>
  );

  const historySide = (
    <>
      <form className="flex items-end gap-1.5" onSubmit={search}>
        <label className="flex min-w-0 flex-1 flex-col gap-1 text-[0.8125rem]">
          {t('live.historySearch')}
          <input
            type="text"
            autoComplete="off"
            className="h-7 rounded-md border border-hairline bg-transparent px-2 text-[0.84375rem] text-text outline-none focus-visible:border-text-muted"
            value={live.name}
            onChange={(event) => useLiveStore.setState({ name: event.target.value })}
          />
        </label>
        <Button type="submit" size="sm" disabled={live.searching || live.name.trim() === ''}>
          {t('live.search')}
        </Button>
      </form>
      {live.historyError && (
        <p role="alert" className="mt-1 text-[0.8125rem] text-engine-error">
          {errorText(live.historyError)}
        </p>
      )}
      {live.player &&
        !live.historyBusy &&
        !live.historyComplete &&
        (live.historyError || live.history.length > 0) && (
          <div className="mt-1">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => void retryArchive(ctx.transport)}
            >
              {t('live.retry')}
            </Button>
          </div>
        )}
      {(live.searching || (live.historyBusy && live.history.length === 0)) && (
        <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.loading')}</p>
      )}
      {!live.searching &&
        !live.historyBusy &&
        !live.historyError &&
        live.searched &&
        live.players.length === 0 && (
          <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.noPlayer')}</p>
        )}
      {!live.player && live.players.length > 0 && (
        <ul className="mt-1 flex flex-col">
          {live.players.map((hit) => (
            <li key={hit.pid}>
              <button
                type="button"
                data-live-player={hit.pid}
                className="w-full truncate rounded-sm px-1.5 py-1 text-left text-[0.84375rem] hover:bg-divider-soft focus-visible:bg-divider-soft focus-visible:outline-none"
                onClick={() => void choosePlayer(ctx.transport, hit)}
              >
                {hit.name}
              </button>
            </li>
          ))}
        </ul>
      )}
      {live.player && (
        <div className="mt-2">
          <div className="flex items-center gap-2 text-[0.8125rem]">
            <span className="min-w-0 flex-1 truncate font-medium">{live.player.name}</span>
            <span className="text-[0.75rem] text-text-muted">
              {t('live.totalGames', { count: live.historyTotal })}
            </span>
            <Button type="button" variant="ghost" size="sm" onClick={leavePlayer}>
              {t('live.changePlayer')}
            </Button>
          </div>
          {!live.historyBusy && !live.historyError && live.history.length === 0 && (
            <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.historyEmpty')}</p>
          )}
          {live.historyBusy && live.history.length > 0 && (
            <div
              role="progressbar"
              aria-label={progressText}
              aria-valuemin={0}
              aria-valuenow={live.history.length}
              aria-valuemax={live.historyTotal}
              className="mt-1 flex flex-col gap-1 text-[0.75rem] text-text-muted"
            >
              <span>{progressText}</span>
              <span className="h-1 overflow-hidden rounded-full bg-divider-soft">
                <span
                  className="block h-full bg-text-muted"
                  style={{ width: `${progressPercent}%` }}
                />
              </span>
            </div>
          )}
          {live.history.length > 0 && (
            <div className="mt-2 flex flex-col gap-1.5">
              <input
                type="text"
                autoComplete="off"
                aria-label={t('live.archiveFilter')}
                placeholder={t('live.archiveFilter')}
                className="h-7 rounded-md border border-hairline bg-transparent px-2 text-[0.84375rem] text-text outline-none focus-visible:border-text-muted"
                value={filter.text}
                onChange={(event) => setArchiveFilter({ text: event.target.value })}
              />
              <div className="flex flex-wrap items-center gap-1.5 text-[0.8125rem]">
                {yearSelect(FROM)}
                <span className="text-text-muted">{t('live.yearRange')}</span>
                {yearSelect(TO)}
                <select
                  aria-label={t('live.order')}
                  className={`${infoInputClass} ml-auto`}
                  value={filter.order}
                  onChange={(event) =>
                    setArchiveFilter({ order: event.target.value as ArchiveOrder })
                  }
                >
                  {ORDERS.map((order) => (
                    <option key={order.value} value={order.value}>
                      {t(order.label)}
                    </option>
                  ))}
                </select>
              </div>
              {isFiltering(filter) && (
                <p className="text-[0.75rem] text-text-muted">
                  {live.historyComplete
                    ? t('live.matches', { count: shownGames.length })
                    : t('live.matchesPartial', {
                        count: shownGames.length,
                        loaded: live.history.length,
                        total: live.historyTotal,
                      })}
                </p>
              )}
              {shownGames.length === 0 && (
                <p className="text-[0.8125rem] text-text-muted">{t('live.noMatch')}</p>
              )}
            </div>
          )}
          {shownGames.length > 0 && (
            <ul className="mt-1 flex flex-col">
              {shownGames.map((game) => {
                const current = isCurrent(live.openedHistory, game.id);
                return (
                  <li key={game.id}>
                    <button
                      type="button"
                      data-live-history={game.id}
                      aria-current={current ? 'true' : undefined}
                      className={`flex w-full flex-col gap-0.5 rounded-sm border-l-2 px-1.5 py-1.5 text-left hover:bg-divider-soft focus-visible:bg-divider-soft focus-visible:outline-none ${
                        current ? 'border-engine-error bg-engine-error/10' : 'border-transparent'
                      }`}
                      onClick={() => void openArchive(game.id)}
                    >
                      <span className="flex items-center gap-2 text-[0.84375rem]">
                        <span className="min-w-0 flex-1 truncate">{game.event}</span>
                        {game.result && (
                          <span className="flex-none text-[0.75rem] text-text-muted">
                            {t('live.result', { result: game.result })}
                          </span>
                        )}
                      </span>
                      <span className="flex flex-wrap items-center gap-x-2 text-[0.75rem] text-text-muted">
                        <span className="truncate">
                          {t('live.versus', {
                            black: withRank(game.black, game.blackRank),
                            white: withRank(game.white, game.whiteRank),
                          })}
                        </span>
                        <span>{game.date}</span>
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}
    </>
  );

  return (
    <div className="flex h-full min-h-0 flex-col px-3 py-2.5">
      <div className="mb-2 flex flex-none items-center gap-2">
        <div className="flex items-center gap-1" role="tablist">
          <Button
            type="button"
            role="tab"
            aria-selected={side === LIVE}
            variant={side === LIVE ? 'secondary' : 'ghost'}
            size="sm"
            onClick={() => setSide(LIVE)}
          >
            {t('live.tabLive')}
          </Button>
          <Button
            type="button"
            role="tab"
            aria-selected={side === HISTORY}
            variant={side === HISTORY ? 'secondary' : 'ghost'}
            size="sm"
            onClick={() => setSide(HISTORY)}
          >
            {t('live.tabHistory')}
          </Button>
        </div>
        {side === LIVE && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="ml-auto"
            disabled={live.manualBusy}
            aria-busy={live.manualBusy}
            onClick={() => void refreshLive(ctx.transport, MANUAL)}
          >
            {t('live.refresh')}
          </Button>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">{side === LIVE ? liveSide : historySide}</div>
    </div>
  );
}
