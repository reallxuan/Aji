import { useEffect, useState } from 'react';
import { getAppInfo } from '../transport/api';
import type { AppInfo } from '../transport/generated/AppInfo';
import type { OsKind } from '../transport/generated/OsKind';
import type { Transport } from '../transport/transport';
import { useTransport } from '../transport/TransportProvider';

const asked = new WeakMap<Transport, Promise<AppInfo | null>>();

/** What the backend says about the machine, asked once per transport; `null` until it answers. */
export function useAppInfo(): AppInfo | null {
  const transport = useTransport();
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    let active = true;
    let answer = asked.get(transport);
    if (!answer) {
      answer = getAppInfo(transport).then(
        (info) => info,
        () => null,
      );
      asked.set(transport, answer);
    }
    void answer.then((value) => {
      if (active) setInfo(value);
    });
    return () => {
      active = false;
    };
  }, [transport]);
  return info;
}

/** The system the app runs on, asked once per transport; `null` until it answers. */
export function useOs(): OsKind | null {
  return useAppInfo()?.os ?? null;
}
