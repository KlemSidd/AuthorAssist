/**
 * Listeners registered from a component. `add` takes the promise `listen()`
 * returns; `dispose` removes everything, including listeners whose
 * registration finishes after the component is gone.
 */
export type Unlisten = () => void;

export function listenerBag() {
  let disposed = false;
  const offs: Unlisten[] = [];
  return {
    add(p: Promise<Unlisten>): void {
      void p.then(
        (off) => {
          if (disposed) off();
          else offs.push(off);
        },
        () => {},
      );
    },
    dispose(): void {
      disposed = true;
      for (const off of offs.splice(0)) {
        try {
          off();
        } catch {
          // One failing unlisten must not leave the rest registered.
        }
      }
    },
  };
}
