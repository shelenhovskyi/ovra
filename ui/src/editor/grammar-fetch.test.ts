import { beforeEach, describe, expect, test, vi } from "vitest";
import { fetchedGrammar, fetchGrammarsWith } from "./grammar-fetch";

describe("fetched grammars", () => {
  const call = vi.fn();

  beforeEach(() => {
    call.mockReset();
    fetchGrammarsWith({ call } as never);
  });

  test("asks the core once per run and hands over the bytes", async () => {
    call.mockResolvedValue({ type: "grammars.grammar", data: { base64: "AGFzbQ==" } });
    const first = await fetchedGrammar("swift/tree-sitter-swift.wasm");
    const again = await fetchedGrammar("swift/tree-sitter-swift.wasm");
    expect([...first]).toEqual([0, 0x61, 0x73, 0x6d]);
    expect(again).toBe(first);
    expect(call).toHaveBeenCalledTimes(1);
    expect(call).toHaveBeenCalledWith({ method: "grammars.get", params: { file: "swift/tree-sitter-swift.wasm" } });
  });

  test("offline fails this time and tries again on the next open", async () => {
    call.mockRejectedValueOnce(new Error("could not fetch the grammar"));
    await expect(fetchedGrammar("kotlin/tree-sitter-kotlin.wasm")).rejects.toThrow("could not fetch");
    call.mockResolvedValue({ type: "grammars.grammar", data: { base64: "AA==" } });
    expect([...(await fetchedGrammar("kotlin/tree-sitter-kotlin.wasm"))]).toEqual([0]);
    expect(call).toHaveBeenCalledTimes(2);
  });
});
