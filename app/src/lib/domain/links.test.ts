import { describe, expect, it } from "vitest";
import { fileNameOf, looksLikePage } from "./links";

describe("link helpers", () => {
  it("names files after the last path segment", () => {
    expect(fileNameOf("https://a.test/dir/My%20File.zip?x=1")).toBe("My File.zip");
    expect(fileNameOf("https://a.test/")).toBe("a.test");
  });

  it("tells pages from files", () => {
    expect(looksLikePage("https://a.test/about")).toBe(true);
    expect(looksLikePage("https://a.test/index.php?id=2")).toBe(true);
    expect(looksLikePage("https://a.test/setup.exe")).toBe(false);
  });
});
