import { afterEach, describe, expect, it, vi } from 'vitest';
import { relayConfig, showAfter, routeDuration, tryRoutes } from '../apps/web/src/launch-route';

describe('Dorham native startup routes', () => {
  it('keeps quick starts quiet without extending the route budget', () => {
    expect(showAfter).toBe(2500);
    expect(routeDuration).toBe(11000);
  });
  it('honors a manual relay request and returns to direct if unavailable', async () => {
    for (const available of [true,false]) {
      const select = vi.fn(async (backup:boolean) => { if (backup && !available) throw Error('unavailable'); });
      expect(await tryRoutes(select, async () => true, vi.fn(), true)).toBe(true);
      expect(select.mock.calls).toEqual(available ? [[true]] : [[true],[false]]);
    }
  });
  afterEach(() => vi.useRealTimers());
  it('uses the main server immediately when healthy', async () => {
    const select = vi.fn(async () => {});
    const report = vi.fn();
    expect(await tryRoutes(select, async () => true, report)).toBe(true);
    expect(select.mock.calls).toEqual([[false]]);
    expect(report.mock.calls).toEqual([['primary'], ['connected']]);
  });
  it('reserves the full primary interval and cancels a hung probe', async () => {
    vi.useFakeTimers();
    let aborted = false, via = false;
    const run = tryRoutes(async value => { via = value; }, signal => via ? Promise.resolve(true)
      : new Promise(resolve => signal.addEventListener('abort', () => { aborted = true; resolve(false); })), vi.fn());
    await vi.advanceTimersByTimeAsync(10999);
    expect(via).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(await run).toBe(true);
    expect(via && aborted).toBe(true);
  });
  it('retries temporary failures on primary without touching the relay', async () => {
    vi.useFakeTimers();
    const select = vi.fn(async () => {});
    const result = tryRoutes(select, vi.fn().mockRejectedValueOnce(Error('offline')).mockResolvedValue(true), vi.fn());
    await vi.advanceTimersByTimeAsync(1000);
    expect(await result).toBe(true);
    expect(select).toHaveBeenCalledTimes(1);
  });
  it('finishes with a failure if neither route is healthy', async () => {
    vi.useFakeTimers();
    const report = vi.fn();
    const run = tryRoutes(async () => {}, async () => false, report);
    await vi.advanceTimersByTimeAsync(routeDuration*2);
    expect(await run).toBe(false);
    expect(report.mock.calls).toEqual([['primary'], ['backup'], ['failed']]);
  });
  it('only redirects the Dorham TURN server on backup, preserving fresh credentials', () => {
    const config = { iceServers: [{ urls: ['turns:turn.dorhamapp.ir:443?transport=tcp'], username: 'test', credential: 'example' }] };
    expect(relayConfig(config,0)).toBe(config);
    expect(relayConfig(config,27000)).toEqual({ iceTransportPolicy:'relay', iceServers:[{urls:'turn:127.0.0.1:27000?transport=tcp', username:'test',credential:'example'}] });
    const other = {iceServers:[{...config.iceServers[0],urls:'turns:turn.dorhamapp.ir.example.com'}]};
    expect(relayConfig(other,27000)).toBe(other);
  });
});
