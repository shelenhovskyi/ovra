// A store shared per transport is made the first time any component asks
// for it. Made inside that component, its `$derived` fields would belong to
// the component and stop following their sources once it is gone (Svelte's
// derived_inert): a Needs you count or a hint would then stay stale.

/** Makes a shared store outside whichever component asked first. */
export function unowned<T>(make: () => T): T {
  let made: T | undefined;
  $effect.root(() => {
    made = make();
  });
  return made as T;
}
