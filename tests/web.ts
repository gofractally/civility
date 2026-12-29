import { once, suite } from "./spec";
import { codec } from "../site/wire.js";

const { describe, expect, it } = suite("Dashboard");
describe("Plugin interface", () => {
    it("frames the dashboard call as a PSSZ pair with empty arguments", () => {
        const expected = Uint8Array.of(8,0,0,0,8,0,0,0,17,0,0,0, ...new TextEncoder().encode("dashboard"));
        expect(codec.request("dashboard")).toEqual(expected);
    });
    it("keeps the application, account and text separate when previewing", () => {
        const expected = Uint8Array.of(8,0,0,0,8,0,0,0,15,0,0,0, ...new TextEncoder().encode("preview"),
            12,0,0,0,12,0,0,0,16,0,0,0,21,0,0,0, ...new TextEncoder().encode("chatalicegood"));
        expect(codec.request("preview", ["chat", "alice", "good"])).toEqual(expected);
    });
    it("decodes the decision and retains the policy, model and all eight scores", () => {
        const scores = Uint8Array.of(1,2,3,4,5,6,7,8);
        const verdict = Uint8Array.of(17,0,0,0,2,4,0,0,0,17,0,0,0,32,0,0,0,1,0,0,0,...scores);
        expect(codec.result("preview", verdict)).toMatchObject({
            action: 2, categories: 4, policy_version: 32, model_version: 1, scores,
        });
    });
    it("rejects a truncated response instead of treating it as approval", () => {
        expect(() => codec.result("preview", Uint8Array.of(17,0,0,0,0))).toThrow();
    });
    it("preserves distinct choices to submit or abandon a report draft", () => {
        expect(codec.request("finish", ["id", true])).not.toEqual(codec.request("finish", ["id", false]));
    });
});
const runner = globalThis as typeof globalThis & {
    __psideTests?: unknown;
    __psideDiscover?: boolean;
    __psideFilter?: [string,string][];
};
const report = await once(runner.__psideDiscover, runner.__psideFilter);
runner.__psideTests = { ...report, status: report.failed ? "failed" : "passed" };
