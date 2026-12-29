# Installing Civility on a host

Add the repository as `apps/civility`. Install the folder produced by psidk using its generated `psibase.json`. Register the service and query code from that file. The desktop and browser need a Supervisor with personal text checks enabled. Installing the app alone does not add Supervisor methods.

## Shared browser files

The `common` helper and models are platform files. Stage them under CommonApi once for all callers. Use a separate directory outside the app source tree. The following example starts in the Civility repository. The model downloader requires Python 3 and curl. The lexical module uses Cargo with the `wasm32-unknown-unknown` target installed.

```sh
python3 tools/models/assets.py --models ../civility-inputs
python3 tools/models/assets.py --check --models ../civility-inputs
cargo build --release --locked --target wasm32-unknown-unknown --manifest-path tools/lexical/Cargo.toml --target-dir ../civility-build
python3 tools/stage.py ../host/common --models ../civility-inputs --lexical ../civility-build/wasm32-unknown-unknown/release/civility_lexical.wasm
node tools/check-runtime.mjs ../host/common
```

For an offline host, supply a prepared input directory and lexical module to the staging command directly. The script checks the size and SHA-256 of each required browser asset against [the inventory](tools/models/assets.json). It refuses to overwrite existing Civility paths. Use Node 22 or newer for the smoke test. It exercises the real models with network fetch disabled.

Serve `/common/civility.js` and `/common/civility.css` on consumer origins. The browser worker imports `/common/civility/models/classifier.mjs` and its siblings. Serve module scripts with a JavaScript MIME type and Wasm with `application/wasm`. Allow same-origin module workers and Wasm for the Supervisor. Keep weights, credentials, native libraries and private report stores out of the app and out of Git.

## Broker and host

1. Check consumer declarations and existing user grants before dispatching typed plugin calls. The consumer supplies the text, author, scope, item and direction. Use the authenticated calling app as the origin. Use `@contacts` for user-authorized contact data and local blocks.
2. The Civility plugin calls `@ai.moderate_text`. Only `@ai` should be able to call the host's `classify_text` method. The host receives UTF-8, limited to 16 KiB per request. Use the staged classifier, enforce per-origin and total work limits, and return eight score bytes ordered by profanity, insult, threat, hate, violence, sexual content, toxicity and harassment. Reject invalid requests and unavailable models. A failed check is not approval.
3. The optional `@ai.moderation_models` and `@ai.review_text` calls require a compatible AI plugin. Limit review calls to Civility and respect the user's model grants. Remote review can expose private messages. Do not send text off-device as an automatic fallback.
4. A consumer can open a draft with `open_report`. The user must explicitly approve publication. A separate operator-provided private reporting form can be mounted at `/report`. Deploying Civility does not create that endpoint.

Install [Veil](https://github.com/gofractally/veil) separately for image checks. Its own shared files can coexist in the same CommonApi tree. Preserve the app-specific broker checks for both providers.
