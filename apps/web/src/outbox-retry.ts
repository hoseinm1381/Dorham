type Row = { requestId: string; conversationId: string; state?: 'failed' };
const retryStatus = new Set([408, 425, 429, 500, 502, 503, 504]);

export class OutboxRetries {
  private pending = new Map<string, { at: number; delay: number; invalid: number }>();

  clear(id: string) { this.pending.delete(id); }
  resume() { for (const entry of this.pending.values()) entry.at = 0; }

  // Only the first queued item in each conversation can run. Sleep until the
  // earliest retry when every conversation has a transient failure.
  next<T extends Row>(rows: T[], now: number) {
    const queued = new Set(rows.filter(row => !row.state).map(row => row.requestId));
    for (const id of this.pending.keys()) if (!queued.has(id)) this.clear(id);
    let next: { item: T; delay: number } | undefined;
    const seen = new Set<string>();
    for (const item of rows) {
      if (item.state || seen.has(item.conversationId)) continue;
      seen.add(item.conversationId);
      const delay = (this.pending.get(item.requestId)?.at ?? 0) - now;
      if (delay <= 0) return { item, delay: 0 };
      if (!next || delay < next.delay) next = { item, delay };
    }
    return next;
  }

  defer(id: string, cause: unknown, now: number) {
    const error = cause as { status?: number; code?: string } | null;
    const previous = this.pending.get(id);
    const malformed = error?.code === 'INVALID_RESPONSE';
    const invalid = (previous?.invalid ?? 0) + Number(malformed);
    if (invalid > 3 || (!malformed && error?.status && !retryStatus.has(error.status))) {
      this.clear(id);
      return false;
    }
    const delay = Math.min((previous?.delay ?? 1000) * 2, 30000);
    this.pending.set(id, { at: now + delay + Math.random() * 400, delay, invalid });
    return true;
  }
}
