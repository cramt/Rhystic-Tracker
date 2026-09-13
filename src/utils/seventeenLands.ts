import { invoke } from '@tauri-apps/api/core';

// 17Lands publishes aggregate limited performance for every Arena set. The data
// is fetched here in the frontend and handed to Rust for storage, matching how
// Scryfall metadata is already handled (see cardImageCache.ts and
// refresh_set_metadata) — the Rust side carries no HTTP client.
const CARD_RATINGS_URL = 'https://www.17lands.com/card_ratings/data';

// 17Lands is a free community service with no API key and no published rate
// limit. One request per set+format per day is all the assistant needs, since
// aggregate win rates over millions of games do not move meaningfully faster
// than that.
const REFRESH_AFTER_MS = 24 * 60 * 60 * 1000;

type RatingsStatus = { cached: boolean; fetched_at?: string; card_count?: number };

const inFlight = new Map<string, Promise<boolean>>();

function isStale(status: RatingsStatus): boolean {
  if (!status.cached || !status.fetched_at) return true;
  const fetchedAt = Date.parse(status.fetched_at);
  if (Number.isNaN(fetchedAt)) return true;
  return Date.now() - fetchedAt > REFRESH_AFTER_MS;
}

async function fetchRatings(setCode: string, format: string, retries = 2): Promise<unknown[]> {
  const url = `${CARD_RATINGS_URL}?expansion=${encodeURIComponent(setCode)}&format=${encodeURIComponent(format)}`;

  for (let attempt = 0; attempt <= retries; attempt++) {
    try {
      const resp = await fetch(url, {
        headers: {
          // Identify the client so 17Lands can see who the traffic belongs to.
          'User-Agent': 'RhysticTracker (https://github.com/Balthazzahr/Rhystic-Tracker)',
        },
      });
      if (resp.status === 429 || resp.status >= 500) {
        await new Promise((r) => setTimeout(r, 500 * (attempt + 1) * 2));
        continue;
      }
      if (!resp.ok) throw new Error(`17Lands responded ${resp.status}`);
      const data = await resp.json();
      return Array.isArray(data) ? data : [];
    } catch (err) {
      if (attempt === retries) throw err;
      await new Promise((r) => setTimeout(r, 500 * (attempt + 1)));
    }
  }
  return [];
}

/**
 * Ensures ratings for a set+format are cached locally, fetching from 17Lands
 * only when absent or a day old. Returns whether usable ratings are present.
 *
 * Concurrent calls for the same set+format share one request, since the draft
 * view polls and would otherwise fire a burst on the first pack.
 */
export async function ensureDraftRatings(setCode: string, format: string): Promise<boolean> {
  if (!setCode || !format) return false;
  const key = `${setCode}:${format}`;

  const existing = inFlight.get(key);
  if (existing) return existing;

  const task = (async () => {
    let status: RatingsStatus = { cached: false };
    try {
      status = await invoke<RatingsStatus>('get_draft_ratings_status', { setCode, format });
    } catch {
      // Treat a status failure as "not cached" and try to fetch.
    }

    if (!isStale(status)) return true;

    try {
      const cards = await fetchRatings(setCode, format);
      if (cards.length === 0) {
        // A set 17Lands has no data for yet. Keep whatever is cached.
        return status.cached;
      }
      await invoke('save_draft_ratings', { setCode, format, cards });
      return true;
    } catch (err) {
      console.error(`[17Lands] failed to refresh ${key}:`, err);
      // Stale data still beats no data, so report success if we have any.
      return status.cached;
    }
  })();

  inFlight.set(key, task);
  try {
    return await task;
  } finally {
    inFlight.delete(key);
  }
}
