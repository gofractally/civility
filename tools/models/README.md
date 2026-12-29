# Civility text classifiers

These engines work locally. After installation they require no API key, server-side inference or cloud access. The browser fetches its model and runtime from the same origin. The signed-in app supplies the source, preferences and policy outside the model. Never send the text or reputation records to an asset host.

## Application interface

Import `classify(text)` from [classifier.mjs](../../models/classifier.mjs) in a secure browser context or Node 22+. It returns a promise of eight finite numbers in [0, 1]. The order is profanity, insult, threat, hate, violence, sexual, toxicity, harassment. The host can quantize them as `round(score * 255)` for a PSSZ fixed array. Text remains UTF-8. The JSON tokenizer files contain fixed dictionaries, and the JSON measurements are from synthetic examples only.

`classify` combines the Rust lexical classifier and the two neural models by category maximum. `classifyNeural` is the neural-only path used for the benchmark. The browser runs one module worker with a queue limit of 32. The caller must interpret an exception, an unsupported locale, or a failed native call as inconclusive. No failure should be mapped to an all-zero passing result. Each neural operation accepts nonempty UTF-8 up to 16 KiB, inclusive, with independent 126-token body windows per tokenizer, 16 overlapping tokens, and per-category maxima across all windows. For larger articles split before calling this API.

A browser deployment needs the `models` folder's `.mjs`, `.json`, `.bin` and `.wasm` files, including `lexical.wasm`. Serve modules as JavaScript, WASM as `application/wasm` and permit same-origin workers and WebAssembly. The Mac-specific files can be omitted on web hosts. The portable pair is 253,217,989 bytes before runtime and vocabulary files. The first check loads both models. Prefer a single persistent worker for the client session, with a fresh worker at account changes.

## Apple Silicon

The native host loads `libcivility.dylib` from a trusted installation with its two compiled models, `tokenizer.cjs` and both tokenizer JSON files. These three tokenizer assets are individually SHA-256 checked. A fresh JavaScriptCore context implements the same tokenizers without DOM, filesystem or network APIs. No application-supplied JS executes there. The FP16 Core ML model pair accepts token IDs and an attention mask. The C ABI returns only neural scores. Merge with the same lexical scan used by the portable route.

```c
void *civility_load(const char *installed_directory);
int32_t civility_scan(void *state, const uint8_t *utf8, size_t size, uint8_t output[8]);
void civility_release(void *state);
```

Load returns null on failure. Keep the handle alive for a session, serialize checks and never release a handle while a call is active. Scan returns 1 on success or 0 on error. Output is meaningful only on success. Model execution uses `cpuAndNeuralEngine`, allowing Core ML to split computation across the CPU and ANE. This is a dedicated classifier pair. It does not require enabling Apple Intelligence or authorizing a chat model. Any optional contextual AI review belongs to a separate service.

## Rebuild

From this directory, `python3 assets.py --check` verifies installed files against [assets.json](assets.json). `python3 assets.py` fetches missing pinned files. Existing mismatches are left untouched. The Rust lexical files are built separately by Civility. The optional guard model is only a comparator and adds no application dependency.

For native conversion, use macOS 15 or newer on Apple Silicon with Xcode, Python 3.11 and these exact tested packages. Run the build in a clean project copy without existing compiled model directories.

```sh
python3.11 -m venv /tmp/civility-convert
/tmp/civility-convert/bin/python -m pip install torch==2.8.0 coremltools==9.0 numpy==2.2.6 onnx==1.19.1 onnxruntime==1.32.0
PYTHON=/tmp/civility-convert/bin/python ./build.sh
python3 abi.py
```

Core ML Tools 9 warns that its tested PyTorch version is 2.7. The conversion here used 2.8.0 with explicit logit checks. [convert.py](convert.py) accepts only the exact ONNX graphs listed in the manifest. It dequantizes their weight tensors, reconstructs the BERT and disentangled-attention DeBERTa layers, folds the relative-position projections at 128 tokens and exports FP16 ML Programs. It downloads no model Python and deserializes no pickle. Native and portable activations use different precision, so scores can differ. Review threshold behavior on a representative corpus before relying on hard blocks.

## Measurement

Use a separate terminal, a local Chrome installation and Playwright Core 1.65.1 with WebKit installed. Set `PLAYWRIGHT_CORE` to the absolute directory of the local playwright-core module. To avoid replacing the supplied measurements, run in a separate project copy.

```sh
export PLAYWRIGHT_CORE=/absolute/path/to/node_modules/playwright-core
./run.sh
```

To include the optional comparator, run `python3 assets.py --comparison /absolute/scratch/guard` and `./run.sh /absolute/scratch/guard`. That comparator runs with the same Node WASM code on the same fixed samples. It is trained for AI prompts and responses and has a different taxonomy, so these timings do not establish equivalence. [Benchmark report](../../bench/README.md)

## Model interpretation and notices

- [Toxic-BERT](https://huggingface.co/unitary/toxic-bert) uses the [pinned Xenova ONNX export](https://huggingface.co/Xenova/toxic-bert/tree/65cbc2607cb7fad64f98d1e8a5a3d1f8577895fd). We use independent sigmoid outputs, mapping obscene to profanity, identity hate to hate, threat and insult directly and the maximum of toxic and severe toxic to toxicity. [Apache 2.0](notices/Apache-2.0.txt)
- [KoalaAI Text-Moderation](https://huggingface.co/KoalaAI/Text-Moderation/tree/838ade0edb66dcffc5532d08ff6ed5c899abfb5c) is a single-label classifier. We apply softmax, combine H and H2 for hate, use H2 for threatening hate, V and V2 for violence, S and S3 for sexual and HR for harassment. Self-harm is outside the current Civility categories. The transforms and native model conversions described here modify upstream files. See [author notice](notices/KoalaAI-NOTICE.md) and [CodeML OpenRAIL-M 0.1](notices/CodeML_OpenRAIL-M_v0.1.txt), obtained from [BigCode](https://huggingface.co/spaces/bigcode/license/tree/eaeef6a7e18d36ec6231665d5b4a744084088ec3).
- Both primary classifiers target English and may overflag identity terms, reporting or quotations. Scores are signals for a private display policy, never a verified fact about a person. Switching languages, changing the model revision or changing tokenizer settings requires recalibration.
- [Content Safety Guard Small](https://huggingface.co/Horizon-Labs/content-safety-guard-small/tree/1d4b2132d47a9f8f05b59310ef825403a44f5a43) was used only for a benchmark. The distribution excludes its weights and vocabulary.
- [ONNX Runtime Web 1.23.2](notices/ONNXRuntime-LICENSE), [third-party notices](notices/ONNXRuntime-ThirdPartyNotices.txt) and [Hugging Face Tokenizers 0.3.0](notices/Tokenizers-LICENSE) power the portable implementation.
