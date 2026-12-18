import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate, syncFoxWindow } from '../game/actions';
import { useGameStore } from '../game/gameStore';
import { useActionContext } from '../game/useActionContext';
import { useFollowStore } from '../live/followStore';
import { followStop, syncKeepBehind } from '../transport/api';
import type { FollowStatus } from '../transport/generated/FollowStatus';

const DOT: Record<FollowStatus, string> = {
  live: 'bg-engine-error animate-pulse',
  upcoming: 'bg-text-muted',
  failing: 'bg-score',
  finished: 'bg-engine-ok',
  otherGame: 'bg-score',
  minimised: 'bg-text-muted',
  unreadable: 'bg-score',
  newGame: 'bg-score',
};

/** The time now, once a second while `ticking`. */
function useNow(ticking: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ticking) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [ticking]);
  return now;
}

const seconds = (ms: number) => Math.max(0, Math.round(ms / 1000));

/**
 * The follow line under the header (live-follow design 6, mockup `live-follow/follow-line`):
 * the source's status, its last move or the moves not seen yet, a way to the last move, and
 * Stop. After the game ends, or the source moves to another game, it stays until closed.
 */
export function FollowLine({ narrow = false }: { narrow?: boolean }) {
  const { t } = useTranslation();
  const ctx = useActionContext();
  const state = useFollowStore((s) => s.state);
  const node = useGameStore((s) => s.snapshot?.node);
  const sourceTip = useGameStore((s) => s.snapshot?.sourceTip ?? null);
  const unseen = useGameStore((s) => s.snapshot?.unseen ?? 0);
  const now = useNow(state !== null);
  if (!state) return null;

  const ended = state.status === 'finished' || state.status === 'otherGame';
  const next = state.nextFetchMs === null ? 0 : seconds(state.nextFetchMs - now);
  const ago = state.lastFetchMs === null ? null : seconds(now - state.lastFetchMs);
  let detail: string;
  switch (state.status) {
    case 'live':
      detail =
        ago === null || narrow || unseen > 0
          ? t('follow.move', { n: state.moves })
          : t('follow.moveUpdated', { n: state.moves, s: ago });
      break;
    case 'upcoming':
      detail = t('follow.waiting', { s: next });
      break;
    case 'failing':
      detail =
        state.lastFetchMs === null
          ? t('follow.retry', { s: next })
          : t('follow.retrySince', {
              time: new Date(state.lastFetchMs).toLocaleTimeString([], {
                hour: '2-digit',
                minute: '2-digit',
              }),
              s: next,
            });
      break;
    case 'finished':
      detail = state.result
        ? t('follow.result', { result: state.result, n: state.moves })
        : t('follow.total', { n: state.moves });
      break;
    case 'otherGame':
      detail = t('follow.otherGameDetail');
      break;
    case 'minimised':
      detail = t('follow.waitingMoves', { count: state.waiting });
      break;
    case 'unreadable':
      detail = t('follow.lastGood', { n: state.moves });
      break;
    case 'newGame':
      detail = t('follow.newGameDetail');
      break;
  }
  const fox = state.source === 'fox';
  const away = !ended && sourceTip !== null && node !== sourceTip;
  const stop = () => {
    // A finished line closes at once; the backend confirms with its event.
    if (ended) useFollowStore.getState().apply(null);
    void followStop(ctx.transport).catch(() => undefined);
  };

  return (
    <div
      data-follow-line={state.status}
      role="status"
      className="flex flex-none items-center gap-2 border-b border-hairline py-1.5 pr-3.5 pl-[18px] text-[0.78125rem]"
    >
      <span className="flex items-center gap-1.5 font-medium whitespace-nowrap">
        <span aria-hidden className={`size-2 flex-none rounded-full ${DOT[state.status]}`} />
        {state.source === 'fox' && state.status === 'live'
          ? t('follow.status.syncing')
          : t(`follow.status.${state.status}`)}
      </span>
      <span className="min-w-0 flex-1 truncate text-text-muted">{detail}</span>
      {unseen > 0 && !ended && (
        <span
          data-follow-unseen
          className="rounded-full bg-divider-soft px-2 text-[0.71875rem] whitespace-nowrap"
        >
          {t('follow.unseen', { count: unseen })}
        </span>
      )}
      {away && (
        <button
          type="button"
          aria-label={t('follow.toLast')}
          className="rounded-md border border-hairline px-2 py-0.5 whitespace-nowrap hover:bg-divider-soft"
          onClick={() => void navigate(ctx, { node: sourceTip })}
        >
          {narrow ? t('follow.toLastShort') : t('follow.toLast')}
        </button>
      )}
      {fox && state.status === 'minimised' && (
        <>
          <button
            type="button"
            className="rounded-md border border-hairline px-2 py-0.5 whitespace-nowrap hover:bg-divider-soft"
            onClick={() => void syncKeepBehind(ctx.transport, false).catch(() => undefined)}
          >
            {t('follow.keepBehind')}
          </button>
          <button
            type="button"
            className="rounded-md px-2 py-0.5 whitespace-nowrap text-text-muted hover:bg-divider-soft hover:text-text"
            onClick={() => void syncKeepBehind(ctx.transport, true).catch(() => undefined)}
          >
            {t('follow.always')}
          </button>
        </>
      )}
      {fox && state.status === 'newGame' && (
        <button
          type="button"
          className="rounded-md border border-hairline px-2 py-0.5 whitespace-nowrap hover:bg-divider-soft"
          onClick={() => void syncFoxWindow(ctx, { reopen: true })}
        >
          {t('follow.openNew')}
        </button>
      )}
      <button
        type="button"
        aria-label={ended ? t('follow.close') : fox ? t('follow.stopSync') : t('follow.stop')}
        className="rounded-md px-2 py-0.5 whitespace-nowrap text-text-muted hover:bg-divider-soft hover:text-text"
        onClick={stop}
      >
        {ended
          ? t('follow.close')
          : narrow
            ? t('follow.stopShort')
            : fox
              ? t('follow.stopSync')
              : t('follow.stop')}
      </button>
    </div>
  );
}
