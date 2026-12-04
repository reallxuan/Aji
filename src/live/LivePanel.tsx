import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { openLive } from '../game/actions';
import { useActionContext } from '../game/useActionContext';
import { clearLiveKey, getLiveList, setLiveKey, type LiveList } from '../transport/api';
import type { LiveGame } from '../transport/generated/LiveGame';
import { toTransportError } from '../transport/transport';

/**
 * The live professional games panel, opened from the game menu: Yike's rooms now, a way to
 * enter the key its web client uses when none is set, and one row per game that opens it.
 */
export function LivePanelContent({ onDone }: { onDone(): void }) {
  const { t } = useTranslation();
  const ctx = useActionContext();
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [games, setGames] = useState<LiveGame[]>([]);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [appKey, setAppKey] = useState('');
  const [appSecret, setAppSecret] = useState('');

  const applyList = useCallback((list: LiveList) => {
    setConfigured(list.configured);
    setGames(list.games);
    setError(null);
  }, []);

  useEffect(() => {
    let active = true;
    getLiveList(ctx.transport).then(
      (list) => {
        if (!active) return;
        applyList(list);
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
      const code = toTransportError(failure).code;
      setError(t(`errors.${code}`));
      // A key Yike has stopped accepting is worth asking for again, with the form.
      if (code === 'liveKeyRejected') setConfigured(false);
    } finally {
      setLoading(false);
    }
  };

  const save = async (event: FormEvent) => {
    event.preventDefault();
    setSaving(true);
    setError(null);
    try {
      setConfigured(await setLiveKey(ctx.transport, appKey, appSecret));
      setAppKey('');
      setAppSecret('');
      await reload();
    } catch (failure) {
      setError(t(`errors.${toTransportError(failure).code}`));
    } finally {
      setSaving(false);
    }
  };

  const clear = async () => {
    setError(null);
    try {
      setConfigured(await clearLiveKey(ctx.transport));
      setGames([]);
      setAppKey('');
      setAppSecret('');
    } catch (failure) {
      setError(t(`errors.${toTransportError(failure).code}`));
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
          {configured === true && (
            <Button type="button" variant="ghost" size="sm" onClick={() => void clear()}>
              {t('live.clearKey')}
            </Button>
          )}
        </div>
      </div>
      {error && (
        <p role="alert" className="mt-1 text-[0.8125rem] text-engine-error">
          {error}
        </p>
      )}
      {loading && <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.loading')}</p>}
      {!loading && configured === false && (
        <form className="flex flex-col gap-2" onSubmit={(event) => void save(event)}>
          <p className="text-[0.8125rem] leading-relaxed text-text-muted">{t('live.keyExplain')}</p>
          <p className="text-[0.78125rem] leading-relaxed text-text-muted">{t('live.keyStored')}</p>
          <label className="flex flex-col gap-1 text-[0.8125rem]">
            {t('live.appKey')}
            <input
              type="text"
              autoComplete="off"
              className="h-7 rounded-md border border-hairline bg-transparent px-2 text-[0.84375rem] text-text outline-none focus-visible:border-text-muted"
              value={appKey}
              onChange={(event) => setAppKey(event.target.value)}
            />
          </label>
          <label className="flex flex-col gap-1 text-[0.8125rem]">
            {t('live.appSecret')}
            <input
              type="password"
              autoComplete="off"
              className="h-7 rounded-md border border-hairline bg-transparent px-2 text-[0.84375rem] text-text outline-none focus-visible:border-text-muted"
              value={appSecret}
              onChange={(event) => setAppSecret(event.target.value)}
            />
          </label>
          <div className="flex justify-end">
            <Button
              type="submit"
              size="sm"
              disabled={saving || appKey.trim() === '' || appSecret.trim() === ''}
            >
              {t('live.save')}
            </Button>
          </div>
        </form>
      )}
      {!loading && configured === true && (
        <>
          {games.length === 0 ? (
            !error && <p className="mt-1 text-[0.8125rem] text-text-muted">{t('live.empty')}</p>
          ) : (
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
                      {game.relayedBy && (
                        <span>{t('live.relayedBy', { name: game.relayedBy })}</span>
                      )}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </div>
  );
}
