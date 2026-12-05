// Which page this window shows. The information and progress dialogs are separate windows of
// the same frontend; Rust sets `__HIZIR_ROUTE__` before the page loads (`confirm/3`,
// `progress/12`, `links/2`). The hash works too, for the browser preview.
export type Route =
  | { page: "main" }
  | { page: "confirm"; id: number }
  | { page: "progress"; id: number }
  | { page: "links"; id: number };

export function parseRoute(text: string): Route {
  const [page, id] = text.replace(/^[#/]+/, "").split("/");
  const number = Number(id);
  const dialogs = ["confirm", "progress", "links"] as const;
  const dialog = dialogs.find((name) => name === page);
  if (dialog && Number.isInteger(number) && number > 0) {
    return { page: dialog, id: number };
  }
  return { page: "main" };
}

export function currentRoute(): Route {
  const injected = (window as { __HIZIR_ROUTE__?: string }).__HIZIR_ROUTE__;
  return parseRoute(injected ?? location.hash);
}
