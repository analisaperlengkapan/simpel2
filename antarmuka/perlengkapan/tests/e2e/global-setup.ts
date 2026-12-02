/**
 * Playwright global setup: keep the saved browser sessions fresh for the whole run.
 *
 * The `setup` project logs every account in once and saves the tokens as storageState. They live 900 s
 * (authenc), and a browser test reads its token when it starts, so any suite longer than 15 minutes
 * ends with tests that begin signed out (see `refreshSavedSessions`). This runs in the runner process
 * for the whole run and rewrites those files every few minutes; tests that start later pick up the
 * fresh tokens, and a test that is already running keeps the one it started with, which stays valid
 * for at least `900 s - interval - the longest test`, far more than the longest test needs.
 *
 * It also refreshes once at the start. In CI the files do not exist yet (the `setup` project writes
 * them a moment later), so that is a no-op there; on a developer machine it replaces the files left
 * over from yesterday's run.
 *
 * `E2E_SESSION_REFRESH_MS` overrides the 8 minute interval; `0` turns the refresh off.
 */
import { request, type FullConfig } from "@playwright/test";
import { refreshSavedSessions } from "./helpers/real-auth";

async function refreshOnce(): Promise<void> {
  const ctx = await request.newContext();
  try {
    const n = await refreshSavedSessions(ctx);
    if (n > 0) console.log(`[e2e] refreshed ${n} saved browser sessions`);
  } catch (e) {
    // A failed refresh is not fatal by itself: the files still hold the previous tokens, valid until
    // they expire, and the next tick tries again.
    console.warn(`[e2e] could not refresh the saved sessions: ${(e as Error).message}`);
  } finally {
    await ctx.dispose();
  }
}

export default async function globalSetup(_config: FullConfig): Promise<() => Promise<void>> {
  const raw = process.env.E2E_SESSION_REFRESH_MS;
  const every = raw === undefined || raw === "" ? 8 * 60 * 1000 : Number(raw);
  if (!(every > 0)) return async () => {};
  await refreshOnce();
  const timer = setInterval(refreshOnce, every);
  timer.unref();
  return async () => {
    clearInterval(timer);
  };
}
