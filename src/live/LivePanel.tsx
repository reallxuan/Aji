import { type FormEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { openLive, openLiveHistory } from '../game/actions';
import { useGameStore } from '../game/gameStore';
import { useActionContext } from '../game/useActionContext';
import type { LiveGame } from '../transport/generated/LiveGame';
import {
  choosePlayer,
  liveRows,
  loadMoreHistory,
  loadOlderLive,
  refreshLive,
  searchPlayers,
  useLiveStore,
  type LiveSide,
} from './liveStore';
import { useLiveRefresh } from './useLiveRefresh';

type Status = LiveGame['status'];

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
  const gameRevision = useGameStore((s) => s.snapshot?.gameRevision);
  const { side } = live;

  useLiveRefresh(ctx.transport, side === LIVE);

  const setSide = (next: LiveSide) => useLiveStore.setState({ side: next });
  const errorText = (code: string) => t(`errors.${code}`);

  const open = async (id: string) => {
    const opened = await openLive(ctx, id);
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
  const backToPlayers = () =>
    useLiveStore.setState({
      player: null,
      history: [],
      historyTotal: 0,
      historyMore: false,
      historyError: null,
    });

  const rows = liveRows(live);
  const isCurrent = (opened: { id: string; gameRevision: number } | null, id: string) =>
    opened !== null && opened.id === id && opened.gameRevision === gameRevision;

  const renderRow = (game: LiveGame) => {
    const current = isCurrent(live.openedLive, game.id);
    return (
      <li key={game.id}>
        <button
          type="button"
          data-live-game={game.id}
          aria-current={current ? 'true' : undefined}
          title={game.relayedBy ? t('live.relayedBy', { name: game.relayedBy }) : undefined}
          className={rowClass(current)}
          onClick={() => void open(game.id)}
        >
          <span className="flex items-center gap-1.5 text-[0.75rem] text-text-muted">
            {game.status === 'live' && (
              <>
                <span
                  aria-hidden="true"
                  className="size-1.5 flex-none animate-pulse rounded-full bg-engine-error"
                />
                <span className="text-engine-error">{t('live.liveNow')}</span>
              </>
            )}
            {game.status === 'upcoming' && <span>{game.startTime}</span>}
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
      {(live.searching || live.historyBusy) && (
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
            <Button type="button" variant="ghost" size="sm" onClick={backToPlayers}>
              {t('live.changePlayer')}
            </Button>
          </div>
          {!live.historyBusy && !live.historyError && live.history.length === 0 && (
            <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.historyEmpty')}</p>
          )}
          {live.history.length > 0 && (
            <ul className="mt-1 flex flex-col">
              {live.history.map((game) => {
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
          {!live.historyBusy && live.history.length > 0 && live.historyMore && (
            <div className="mt-2 flex justify-center">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => void loadMoreHistory(ctx.transport)}
              >
                {t('live.loadMoreGames')}
              </Button>
            </div>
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

/** Temporary: GameMenu's popover still renders this. Task 4 removes it together with the popover. */
// eslint-disable-next-line @typescript-eslint/no-unused-vars
export function LivePanelContent(_props: { onDone(): void }): ReactNode {
  return (
    <div className="h-[24rem] w-[27rem]">
      <LivePanel />
    </div>
  );
}
