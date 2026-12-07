// The routes. Every view is a URL: the Stichtag (`on`) and the Kenntnisstand
// (`known_at`) travel with every link, so a view can be bookmarked, sent and
// screenshotted as it is.

import {
  createRootRoute,
  createRoute,
  createRouter,
  retainSearchParams,
} from "@tanstack/react-router";
import { DeviceView } from "../views/Device.tsx";
import { DueView } from "../views/Due.tsx";
import { HorizonView } from "../views/Horizon.tsx";
import { NotFound } from "../views/NotFound.tsx";
import { PlaceView } from "../views/Place.tsx";
import { Shell } from "./Shell.tsx";

/** The two dates: ISO day and RFC 3339 instant, as the API takes them. */
export interface Dates {
  on?: string | undefined;
  known_at?: string | undefined;
}

/** The due list's filters. */
export interface DueSearch extends Dates {
  overdue?: boolean | undefined;
  year?: number | undefined;
  bauart?: string | undefined;
  stock?: boolean | undefined;
}

const text = (v: unknown, pattern: RegExp) =>
  typeof v === "string" && pattern.test(v) ? v : undefined;

function dates(raw: Record<string, unknown>): Dates {
  const out: Dates = {};
  const on = text(raw.on, /^\d{4}-\d{2}-\d{2}$/);
  const known = text(raw.known_at, /^\d{4}-\d{2}-\d{2}T[\d:.]+(Z|[+-]\d{2}:\d{2})$/);
  if (on) out.on = on;
  if (known) out.known_at = known;
  return out;
}

function dueSearch(raw: Record<string, unknown>): DueSearch {
  const out: DueSearch = dates(raw);
  if (raw.overdue === true || raw.overdue === "true") out.overdue = true;
  if (raw.stock === true || raw.stock === "true") out.stock = true;
  const y = Number(raw.year);
  if (Number.isInteger(y) && y >= 1900 && y <= 2200) out.year = y;
  const b = text(raw.bauart, /^[0-9a-f-]{36}$/);
  if (b) out.bauart = b;
  return out;
}

const root = createRootRoute({
  validateSearch: dates,
  search: { middlewares: [retainSearchParams(["on", "known_at"])] },
  component: Shell,
  notFoundComponent: NotFound,
});

const horizon = createRoute({ getParentRoute: () => root, path: "/", component: HorizonView });
const due = createRoute({
  getParentRoute: () => root,
  path: "/faellig",
  validateSearch: dueSearch,
  component: DueView,
});
const device = createRoute({
  getParentRoute: () => root,
  path: "/geraet/$key",
  component: DeviceView,
});
const place = createRoute({
  getParentRoute: () => root,
  path: "/platz/$key",
  component: PlaceView,
});

export const router = createRouter({
  routeTree: root.addChildren([horizon, due, device, place]),
  defaultPreload: "intent",
  scrollRestoration: true,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
