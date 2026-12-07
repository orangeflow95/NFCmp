import { DurableObject } from "cloudflare:workers";

// NFCMP's TMDB relay: the app and the player ask https://nfcmp.pages.dev (address/), which hands every request
// to this Worker. Only this Worker holds the TMDB key.
// It forwards a few read-only TMDB endpoints, caches the answers and limits requests per IP.
// The key is a Cloudflare secret (`npx wrangler secret put TMDB_KEY`), never in this repo.

// The TMDB endpoints NFCMP uses, and how long their answers are kept (seconds).
const ROUTES = [
  { path: /^\/3\/search\/(multi|company)$/, ttl: 3600 },
  { path: /^\/3\/discover\/(movie|tv)$/, ttl: 6 * 3600 },
  { path: /^\/3\/(movie|tv)\/\d+\/watch\/providers$/, ttl: 6 * 3600 },
  { path: /^\/3\/(movie|tv)\/\d+(\/external_ids)?$/, ttl: 24 * 3600 },
];

// Query parameters passed on to TMDB; anything else is dropped.
const PARAMS = ["query", "page", "include_adult", "with_companies", "sort_by", "language", "region", "year"];

// Requests that reach TMDB, per IP and minute: plenty for searching and a player's nightly check.
const LIMIT = 60;

// One counter per IP (a Durable Object), so every Cloudflare server sees the same count.
export class Limiter extends DurableObject {
  minute = 0;
  count = 0;

  allow() {
    const minute = Math.floor(Date.now() / 60000);
    if (minute !== this.minute) {
      this.minute = minute;
      this.count = 0;
    }
    this.count += 1;
    return this.count <= LIMIT;
  }
}

export default {
  async fetch(request, env, ctx) {
    if (request.method !== "GET") return reply(405, "Only GET is allowed.");
    const url = new URL(request.url);
    const route = ROUTES.find((r) => r.path.test(url.pathname));
    if (!route) return reply(404, "Not a TMDB endpoint this relay forwards.");

    // Same request, same cache entry: sorted, allowed parameters only.
    const upstream = new URL("https://api.themoviedb.org" + url.pathname);
    for (const name of PARAMS.filter((n) => url.searchParams.has(n)).sort()) {
      upstream.searchParams.set(name, url.searchParams.get(name).slice(0, 200));
    }
    const cacheKey = new Request(upstream.toString());
    const cache = caches.default;
    const cached = await cache.match(cacheKey);
    if (cached) return cached;

    // Only requests that reach TMDB count against the limit.
    const ip = request.headers.get("CF-Connecting-IP") || "unknown";
    const counter = env.LIMITER.get(env.LIMITER.idFromName(ip));
    if (!(await counter.allow())) return reply(429, "Too many requests. Try again in a minute.");

    // A v4 read access token starts with "eyJ"; a v3 API key goes in the query.
    const key = env.TMDB_KEY;
    if (!key) return reply(500, "The relay has no TMDB key.");
    const headers = { Accept: "application/json" };
    if (key.startsWith("eyJ")) headers.Authorization = `Bearer ${key}`;
    else upstream.searchParams.set("api_key", key);

    const answer = await fetch(upstream, { headers });
    if (answer.status !== 200) {
      // Don't pass TMDB's message on: a 401 would only say the relay's key is wrong.
      return reply(answer.status === 404 ? 404 : 502, `TMDB answered ${answer.status}.`);
    }
    const response = new Response(answer.body, {
      headers: { "Content-Type": "application/json", "Cache-Control": `public, max-age=${route.ttl}` },
    });
    ctx.waitUntil(cache.put(cacheKey, response.clone()));
    return response;
  },
};

function reply(status, error) {
  return new Response(JSON.stringify({ error }), { status, headers: { "Content-Type": "application/json" } });
}
