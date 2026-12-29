// Check a staged runtime without opening a web server or sending any requests.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
if (!process.argv[2]) throw Error("Pass the staged common directory");
const file = resolve(process.argv[2], "civility/models/classifier.mjs");
globalThis.fetch = async () => { throw Error("Unexpected network access"); };
const { classify } = await import(pathToFileURL(file).href);
const neutral = await classify("Hello there!");
const insult = await classify("You are an awful idiot.");
for (const scores of [neutral, insult]) {
    assert.equal(scores.length, 8);
    assert.ok(scores.every(v => Number.isFinite(v) && v >= 0 && v <= 1));
}
assert.ok(Math.max(...neutral) < 0.25);
assert.ok(insult[1] > 0.7);
await assert.rejects(() => classify("x".repeat(16385)));
console.log("Passed local classification, eight score ranges and text limit.");

