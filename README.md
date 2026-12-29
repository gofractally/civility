# Civility

Civility lets a reader check messages, review an author's history and choose which people to trust. A sender can preview how a message may appear under personal filters before posting. Chat, Forum, Teams and Wiki call the same client plugin. Each reader controls their filter settings.

## Build and test

Open this folder in PsiDE, choose **Build**, then **Tests → Run all**. From a terminal with the [PsiSDK preview](https://github.com/gofractally/psisdk/releases/tag/v0.2.0-preview) and its units pack installed, run

```sh
psidk deps check .
psidk test .
psidk build . --release --out ../civility-release
psidk verify ../civility-release
```

The [manifest](app.toml) and [lock](pside.lock) select the same source inputs in both runners. The suite runs the Rust trust and report tests in Wasm and exercises the dashboard’s PSSZ requests and responses. The build produces the service for `@civility`, its query service at `@civility+1`, a client plugin, a terminal view and the site. The host must separately provide local inference. Follow [the host guide](HOST.md) to stage the shared helpers and models outside the app.

## Using the service

- Open **Preferences** to enable local checks, choose thresholds and set exceptions. **Test a message** previews the result. Personal history remains on the device. Only enable external contextual review if sending the selected text to that provider is acceptable.
- The [plugin](rust/civility-client-plugin/src/lib.rs) checks caller identity and requests local scores from [AI](https://github.com/gofractally/ai). A contact block takes priority over incoming text filters when the user has granted the required access.
- The [service](rust/civility/src/lib.rs) stores explicit reports, appointments and decisions. Signed actions and their contents replicate on the chain. Query restrictions control what the interface displays. Keep sensitive text out of reports.
- See the [integration API](docs/APP-API.md) and [trust implementation](rust/civility-trust/src/lib.rs) for the binary interfaces, per-item evidence, score calculation and report limits. Contact controls are declared in [profile.json](profile.json).

## Borderline messages

An author can compare the effects of strict, standard and relaxed filters. These examples estimate possible outcomes. A reader's settings and individual decisions stay private. Classification errors are possible, especially with quotations, unfamiliar languages and names. A score alone cannot establish misconduct.

## Source and notices

The original Civility dashboard and native tests are preserved in this project. The editable dashboard wire schema lives in [tools/wire.mjs](tools/wire.mjs). The checked-in browser codec lets PsiDE build offline. To regenerate it, use esbuild 0.28.2 with `PSIO` pointing to the PSIO checkout at `c9504032f069cdb49c6d6b7f6cf6a7add4a0413d` and run `node tools/bundle.mjs`. No machine paths are needed at runtime.

See [UI and lexical notices](notices), [classifier licenses](tools/models/notices) and [model details](tools/models/README.md). Review the applicable terms before fetching or redistributing any weights.
