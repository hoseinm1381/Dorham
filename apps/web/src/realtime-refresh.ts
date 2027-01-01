// Socket.IO can recover independently of HTTP. Retry the read, never the mutation
// which first exposed the outage. A new socket invalidates older completions.
export function realtimeRefresh(
  read: (membersChanged: boolean) => Promise<void>,
  setReady: (ready: boolean) => void,
  report: (error: unknown) => void,
) {
  let active = false, busy = false, members = false, pending = false;
  let generation = 0, delay = 2000;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function stop() {
    generation++;
    active = busy = pending = members = false;
    delay = 2000;
    clearTimeout(timer);
    timer = undefined;
    setReady(false);
  }

  function unavailable() {
    if (!active) return;
    setReady(false);
    if (timer || busy) return;
    timer = setTimeout(() => {
      timer = undefined;
      void refresh();
    }, delay);
    delay = Math.min(30000, delay * 2);
  }

  async function refresh() {
    if (!active || busy || timer) return;
    const owner = generation;
    busy = true;
    const changed = members;
    pending = members = false;
    try {
      await read(changed);
    } catch (error) {
      if (owner !== generation) return;
      busy = false;
      members ||= changed;
      const status = (error as {status?: number})?.status;
      if (delay === 2000) report(error);
      if (status && status >= 400 && status < 500 && ![408, 425, 429].includes(status)) {
        setReady(false);
        return;
      }
      unavailable();
      return;
    }
    if (owner !== generation) return;
    busy = false;
    delay = 2000;
    setReady(true);
    if (pending) void refresh();
  }

  return {
    connect() { stop(); active = true; void refresh(); },
    changed() {
      if (!active) return;
      pending = members = true;
      void refresh();
    },
    unavailable,
    stop,
  };
}
