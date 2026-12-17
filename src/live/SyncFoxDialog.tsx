import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from '@/components/ui/dialog';
import { syncFoxWindow } from '../game/actions';
import { useActionContext } from '../game/useActionContext';
import { useSyncFoxStore } from './syncFox';

/**
 * The choice of Fox window when several show a game, or the note that none does (mockup
 * `live-follow/follow-line`, section 5). Mounted once, with the app.
 */
export function SyncFoxDialog() {
  const { t } = useTranslation();
  const ctx = useActionContext();
  const windows = useSyncFoxStore((s) => s.windows);
  const [chosen, setChosen] = useState<string | null>(null);
  const close = () => {
    setChosen(null);
    useSyncFoxStore.setState({ windows: null });
  };
  const none = windows !== null && windows.length === 0;
  const selected = chosen ?? windows?.[0]?.id ?? null;
  return (
    <Dialog open={windows !== null} onOpenChange={(open) => !open && close()}>
      <DialogContent showCloseButton={false}>
        <DialogTitle>{none ? t('sync.noneTitle') : t('sync.chooseTitle')}</DialogTitle>
        {none ? (
          <DialogDescription>{t('sync.noneBody')}</DialogDescription>
        ) : (
          <div role="listbox" aria-label={t('sync.chooseTitle')} className="flex flex-col gap-1.5">
            {windows?.map((w) => (
              <button
                key={w.id}
                type="button"
                role="option"
                aria-selected={w.id === selected}
                className={`truncate rounded-lg border px-2.5 py-2 text-left text-[0.8125rem] ${
                  w.id === selected ? 'border-line bg-divider-soft' : 'border-hairline'
                }`}
                onClick={() => setChosen(w.id)}
              >
                {w.title}
              </button>
            ))}
          </div>
        )}
        <DialogFooter>
          {none ? (
            <Button onClick={close}>{t('sync.ok')}</Button>
          ) : (
            <>
              <Button variant="outline" onClick={close}>
                {t('sync.cancel')}
              </Button>
              <Button
                disabled={selected === null}
                onClick={() => {
                  const id = selected;
                  close();
                  if (id !== null) void syncFoxWindow(ctx, id);
                }}
              >
                {t('sync.start')}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
