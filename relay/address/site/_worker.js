// Every request to https://nfcmp.pages.dev goes to the relay Worker, which holds the key and the rate limit.
export default {
  fetch(request, env) {
    return env.RELAY.fetch(request);
  },
};
