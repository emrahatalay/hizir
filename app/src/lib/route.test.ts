import { describe, expect, it } from "vitest";
import { parseRoute } from "./route";

describe("parseRoute", () => {
  it("reads dialog routes and falls back to the main page", () => {
    expect(parseRoute("confirm/3")).toEqual({ page: "confirm", id: 3 });
    expect(parseRoute("#/progress/12")).toEqual({ page: "progress", id: 12 });
    expect(parseRoute("links/2")).toEqual({ page: "links", id: 2 });
    expect(parseRoute("progress/x")).toEqual({ page: "main" });
    expect(parseRoute("other/2")).toEqual({ page: "main" });
    expect(parseRoute("")).toEqual({ page: "main" });
  });
});
