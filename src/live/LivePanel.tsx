import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { openLive } from '../game/actions';
import { useActionContext } from '../game/useActionContext';
import { getLiveList } from '../transport/api';
import type { LiveGame } from '../transport/generated/LiveGame';
import { toTransportError } from '../transport/transport';

/**
 * The live professional games panel, opened from the game menu: one row per game that opens it.
 * Yike's signing key is read from its own web client by the backend, so there is nothing for the
 * user to set up here.
 */
export function LivePanelContent({ onDone }: { onDone(): void }) {
  const { t } = useTranslation();
  const ctx = useActionContext();
  const [games, setGames] = useState<LiveGame[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const applyList = useCallback((games: LiveGame[]) => {
    setGames(games);
    setError(null);
  }, []);

  useEffect(() => {
    let active = true;
    getLiveList(ctx.transport).then(
      (games) => {
        if (!active) return;
        applyList(games);
        setLoading(false);
      },
      (failure) => {
        if (!active) return;
        setError(t(`errors.${toTransportError(failure).code}`));
        setLoading(false);
      },
    );
    return () => {
      active = false;
    };
  }, [ctx.transport, t, applyList]);

  const reload = async () => {
    setLoading(true);
    setError(null);
    try {
      applyList(await getLiveList(ctx.transport));
    } catch (failure) {
      setError(t(`errors.${toTransportError(failure).code}`));
    } finally {
      setLoading(false);
    }
  };

  const open = async (id: string) => {
    await openLive(ctx, id);
    onDone();
  };

  return (
    <div className="w-[27rem] px-4 py-3.5">
      <div className="mb-2.5 flex items-center gap-2">
        <h4 className="text-[0.875rem] font-medium">{t('live.title')}</h4>
        <div className="ml-auto flex items-center gap-1">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={loading}
            onClick={() => void reload()}
          >
            {t('live.refresh')}
          </Button>
        </div>
      </div>
      {error && (
        <p role="alert" className="mt-1 text-[0.8125rem] text-engine-error">
          {error}
        </p>
      )}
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
                  {game.status === 'upcoming' && (
                    <span>{t('live.startsAt', { date: game.date, time: game.startTime })}</span>
                  )}
                  {game.relayedBy && <span>{t('live.relayedBy', { name: game.relayedBy })}</span>}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
