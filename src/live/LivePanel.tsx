import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { openLive, openLiveHistory } from '../game/actions';
import { useActionContext } from '../game/useActionContext';
import { getLiveHistory, getLiveList, searchLivePlayers } from '../transport/api';
import type { LiveGame } from '../transport/generated/LiveGame';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import type { LivePlayer } from '../transport/generated/LivePlayer';
import { toTransportError } from '../transport/transport';

type Tab = 'live' | 'history';

const LIVE: Tab = 'live';
const HISTORY: Tab = 'history';

/** A page can repeat an entry when the source's list shifts; keep the first copy of each id. */
function appendUnique<T extends { id: string }>(current: T[], next: T[]): T[] {
  const seen = new Set(current.map((item) => item.id));
  return [...current, ...next.filter((item) => !seen.has(item.id))];
}

/** `name (rank)`, or just the name when the source names no rank. */
function withRank(name: string, rank: string): string {
  return rank ? `${name} (${rank})` : name;
}

/**
 * The live professional games panel, opened from the game menu. The live tab lists the current
 * page and can page back through older broadcasts; the history tab searches Yike's public player
 * database and opens one archived game. The signing key and client version are read from Yike's
 * own web client by the backend, so there is nothing for the user to set up here.
 */
export function LivePanelContent({ onDone }: { onDone(): void }) {
  const { t } = useTranslation();
  const ctx = useActionContext();
  const [tab, setTab] = useState<Tab>(LIVE);
  const [error, setError] = useState<string | null>(null);

  const [games, setGames] = useState<LiveGame[]>([]);
  const [more, setMore] = useState(false);
  const [page, setPage] = useState(1);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);

  const [name, setName] = useState('');
  const [players, setPlayers] = useState<LivePlayer[]>([]);
  const [player, setPlayer] = useState<LivePlayer | null>(null);
  const [searched, setSearched] = useState(false);
  const [searching, setSearching] = useState(false);
  const [history, setHistory] = useState<LiveHistoryGame[]>([]);
  const [historyTotal, setHistoryTotal] = useState(0);
  const [historyMore, setHistoryMore] = useState(false);
  const [historyBusy, setHistoryBusy] = useState(false);

  const errorText = useCallback(
    (failure: unknown) => t(`errors.${toTransportError(failure).code}`),
    [t],
  );

  useEffect(() => {
    let active = true;
    getLiveList(ctx.transport, 1).then(
      (list) => {
        if (!active) return;
        setGames(list.games);
        setMore(list.more);
        setPage(1);
        setLoading(false);
      },
      (failure) => {
        if (!active) return;
        setError(errorText(failure));
        setLoading(false);
      },
    );
    return () => {
      active = false;
    };
  }, [ctx.transport, errorText]);

  const refresh = async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await getLiveList(ctx.transport, 1);
      setGames(list.games);
      setMore(list.more);
      setPage(1);
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setLoading(false);
    }
  };

  const loadOlder = async () => {
    setLoadingMore(true);
    setError(null);
    try {
      const list = await getLiveList(ctx.transport, page + 1);
      setGames((current) => appendUnique(current, list.games));
      setMore(list.more);
      setPage(page + 1);
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setLoadingMore(false);
    }
  };

  const loadGames = useCallback(
    async (who: LivePlayer, start: number, append: boolean) => {
      setHistoryBusy(true);
      setError(null);
      try {
        const result = await getLiveHistory(ctx.transport, who.pid, start);
        setHistory((current) => (append ? appendUnique(current, result.games) : result.games));
        setHistoryTotal(result.total);
        setHistoryMore(result.more);
      } catch (failure) {
        setError(errorText(failure));
      } finally {
        setHistoryBusy(false);
      }
    },
    [ctx.transport, errorText],
  );

  const search = async (event: FormEvent) => {
    event.preventDefault();
    const query = name.trim();
    if (!query) return;
    setSearching(true);
    setError(null);
    setSearched(true);
    setPlayers([]);
    setPlayer(null);
    setHistory([]);
    setHistoryTotal(0);
    setHistoryMore(false);
    try {
      const found = await searchLivePlayers(ctx.transport, query);
      setPlayers(found);
      if (found.length === 1) {
        setPlayer(found[0]);
        await loadGames(found[0], 0, false);
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setSearching(false);
    }
  };

  const selectPlayer = async (who: LivePlayer) => {
    setPlayer(who);
    setHistory([]);
    setHistoryTotal(0);
    setHistoryMore(false);
    await loadGames(who, 0, false);
  };

  const backToPlayers = () => {
    setPlayer(null);
    setHistory([]);
    setHistoryTotal(0);
    setHistoryMore(false);
    setError(null);
  };

  const open = async (id: string) => {
    await openLive(ctx, id);
    onDone();
  };

  const openArchive = async (id: string) => {
    await openLiveHistory(ctx, id);
    onDone();
  };

  const switchTab = (next: Tab) => {
    setTab(next);
    setError(null);
  };

  return (
    <div className="w-[27rem] px-4 py-3.5">
      <div className="mb-2 flex items-center gap-2">
        <h4 className="text-[0.875rem] font-medium">{t('live.title')}</h4>
        <div className="ml-auto flex items-center gap-1">
          {tab === 'live' && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={loading}
              onClick={() => void refresh()}
            >
              {t('live.refresh')}
            </Button>
          )}
        </div>
      </div>
      <div className="mb-2 flex items-center gap-1" role="tablist">
        <Button
          type="button"
          role="tab"
          aria-selected={tab === LIVE}
          variant={tab === LIVE ? 'secondary' : 'ghost'}
          size="sm"
          onClick={() => switchTab(LIVE)}
        >
          {t('live.tabLive')}
        </Button>
        <Button
          type="button"
          role="tab"
          aria-selected={tab === HISTORY}
          variant={tab === HISTORY ? 'secondary' : 'ghost'}
          size="sm"
          onClick={() => switchTab(HISTORY)}
        >
          {t('live.tabHistory')}
        </Button>
      </div>
      {error && (
        <p role="alert" className="mt-1 text-[0.8125rem] text-engine-error">
          {error}
        </p>
      )}
      {tab === LIVE ? (
        <div>
          {loading && <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.loading')}</p>}
          {!loading && !error && games.length === 0 && (
            <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.empty')}</p>
          )}
          {!loading && games.length > 0 && (
            <ul className="mt-1 flex max-h-[21rem] flex-col overflow-y-auto">
              {games.map((game) => (
                <li key={game.id}>
                  <button
                    type="button"
                    data-live-game={game.id}
                    className="flex w-full flex-col gap-0.5 rounded-sm px-1.5 py-1.5 text-left hover:bg-divider-soft focus-visible:bg-divider-soft focus-visible:outline-none"
                    onClick={() => void open(game.id)}
                  >
                    <span className="flex items-center gap-2 text-[0.84375rem]">
                      <span className="flex-none rounded-full border border-hairline px-1.5 text-[11px] text-text-muted">
                        {t(`live.status.${game.status}`)}
                      </span>
                      <span className="min-w-0 flex-1 truncate">{game.event}</span>
                      {game.result && (
                        <span className="flex-none text-[0.75rem] text-text-muted">
                          {t('live.result', { result: game.result })}
                        </span>
                      )}
                    </span>
                    <span className="flex flex-wrap items-center gap-x-2 text-[0.75rem] text-text-muted">
                      <span className="truncate">
                        {t('live.versus', { black: game.black, white: game.white })}
                      </span>
                      <span>{t('live.moves', { count: game.moves })}</span>
                      {game.status === 'upcoming' ? (
                        <span>{t('live.startsAt', { date: game.date, time: game.startTime })}</span>
                      ) : (
                        <span>{game.date}</span>
                      )}
                      {game.relayedBy && (
                        <span>{t('live.relayedBy', { name: game.relayedBy })}</span>
                      )}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
          {!loading && games.length > 0 && more && (
            <div className="mt-2 flex justify-center">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                disabled={loadingMore}
                onClick={() => void loadOlder()}
              >
                {t('live.loadOlder')}
              </Button>
            </div>
          )}
        </div>
      ) : (
        <div>
          <form className="flex items-end gap-1.5" onSubmit={(event) => void search(event)}>
            <label className="flex min-w-0 flex-1 flex-col gap-1 text-[0.8125rem]">
              {t('live.historySearch')}
              <input
                type="text"
                autoComplete="off"
                className="h-7 rounded-md border border-hairline bg-transparent px-2 text-[0.84375rem] text-text outline-none focus-visible:border-text-muted"
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <Button type="submit" size="sm" disabled={searching || name.trim() === ''}>
              {t('live.search')}
            </Button>
          </form>
          {(searching || historyBusy) && (
            <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.loading')}</p>
          )}
          {!searching && !historyBusy && !error && searched && players.length === 0 && (
            <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.noPlayer')}</p>
          )}
          {!player && players.length > 0 && (
            <ul className="mt-1 flex max-h-[18rem] flex-col overflow-y-auto">
              {players.map((hit) => (
                <li key={hit.pid}>
                  <button
                    type="button"
                    data-live-player={hit.pid}
                    className="w-full truncate rounded-sm px-1.5 py-1 text-left text-[0.84375rem] hover:bg-divider-soft focus-visible:bg-divider-soft focus-visible:outline-none"
                    onClick={() => void selectPlayer(hit)}
                  >
                    {hit.name}
                  </button>
                </li>
              ))}
            </ul>
          )}
          {player && (
            <div className="mt-2">
              <div className="flex items-center gap-2 text-[0.8125rem]">
                <span className="min-w-0 flex-1 truncate font-medium">{player.name}</span>
                <span className="text-[0.75rem] text-text-muted">
                  {t('live.totalGames', { count: historyTotal })}
                </span>
                <Button type="button" variant="ghost" size="sm" onClick={backToPlayers}>
                  {t('live.changePlayer')}
                </Button>
              </div>
              {!historyBusy && !error && history.length === 0 && (
                <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.historyEmpty')}</p>
              )}
              {history.length > 0 && (
                <ul className="mt-1 flex max-h-[18rem] flex-col overflow-y-auto">
                  {history.map((game) => (
                    <li key={game.id}>
                      <button
                        type="button"
                        data-live-history={game.id}
                        className="flex w-full flex-col gap-0.5 rounded-sm px-1.5 py-1.5 text-left hover:bg-divider-soft focus-visible:bg-divider-soft focus-visible:outline-none"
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
                  ))}
                </ul>
              )}
              {!historyBusy && history.length > 0 && historyMore && (
                <div className="mt-2 flex justify-center">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => void loadGames(player, history.length, true)}
                  >
                    {t('live.loadMoreGames')}
                  </Button>
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** The layout panel. Until it has its own chrome it shows the popover's content and ignores `onDone`. */
export function LivePanel(): ReactNode {
  return <LivePanelContent onDone={() => undefined} />;
}
