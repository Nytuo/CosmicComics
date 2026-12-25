import * as React from 'react';

/**
 * Reading without leaving a trace: no position, no status, no session, and
 * nothing sent to trackers or servers. Lasts until it is turned off or the app
 * is closed.
 */

const KEY = 'incognito';
const listeners = new Set<() => void>();

export const isIncognito = (): boolean => sessionStorage.getItem(KEY) === '1';

export function setIncognito(on: boolean) {
  if (on) sessionStorage.setItem(KEY, '1');
  else sessionStorage.removeItem(KEY);
  listeners.forEach((changed) => changed());
}

export function useIncognito(): [boolean, (on: boolean) => void] {
  const on = React.useSyncExternalStore((changed) => {
    listeners.add(changed);
    return () => listeners.delete(changed);
  }, isIncognito);
  return [on, setIncognito];
}
