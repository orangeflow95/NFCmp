# TMDB relay

The NFCMP app (and later the player) get movie data from [TMDB](https://www.themoviedb.org/), which needs an API key. Rather than ship that key inside the app, where anyone could read it from the app's traffic, the app asks this relay at **https://nfcmp.pages.dev**, and only the relay holds the key.

It forwards only the read-only endpoints NFCMP uses (search, studio titles, where to watch, title details), caches the answers for hours, and allows each IP 60 TMDB requests a minute. It fits in Cloudflare's free plan.

There are two pieces, both on Cloudflare:

- **The relay** (`src/index.js`, `wrangler.toml`): a [Worker](https://developers.cloudflare.com/workers/) named `nfcmp-tmdb` that holds the key, forwards and caches the requests, and counts them per IP with a Durable Object. It has no public address of its own.
- **Its address** (`address/`): a Pages project named `nfcmp` that hands every request to the Worker. Pages projects get an address of their own (`<name>.pages.dev`), while a Worker's `workers.dev` address carries the Cloudflare account's name.

## Run your own

You need a free Cloudflare account and a free TMDB API key (themoviedb.org → Settings → API). Pick your own Pages name if `nfcmp` is taken.

```sh
cd relay
npx wrangler login                     # opens the browser to sign in to Cloudflare
npx wrangler secret put TMDB_KEY       # paste the key when asked; Cloudflare keeps it, not this repo
npx wrangler deploy                    # the relay Worker
cd address
npx wrangler pages project create nfcmp --production-branch main
npx wrangler pages deploy --branch main
```

Then put your address in `TMDB.relay` in `ios/NFCPlayer/CardLookup.swift`. To try it: `curl "https://nfcmp.pages.dev/3/search/multi?query=up"`.

Locally: put `TMDB_KEY=...` in `relay/.dev.vars` (git-ignored) and run `npx wrangler dev` in `relay/`; the app takes `-tmdbRelay http://localhost:8787`.
