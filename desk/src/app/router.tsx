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
import { DevicesView } from "../views/Devices.tsx";
import { FindingsView } from "../views/Findings.tsx";
import { FILTERS, type Filter, GatewaysView } from "../views/Gateways.tsx";
import { HorizonView } from "../views/Horizon.tsx";
import { ImportView } from "../views/Import.tsx";
import { LotView } from "../views/Lot.tsx";
import { LotsView } from "../views/Lots.tsx";
import { NotFound } from "../views/NotFound.tsx";
import { PlaceView } from "../views/Place.tsx";
import { PlanView } from "../views/Plan.tsx";
import { PlansView } from "../views/Plans.tsx";
import { Shell } from "./Shell.tsx";

/** The two dates: ISO day and RFC 3339 instant, as the API takes them. */
export interface Dates {
  on?: string | undefined;
  known_at?: string | undefined;
}

/** The device list's query, in the grammar nameplated reads. */
export interface DevicesSearch extends Dates {
  q?: string | undefined;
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

function devicesSearch(raw: Record<string, unknown>): DevicesSearch {
  const out: DevicesSearch = dates(raw);
  // The server reads and refuses; the address only bounds what it carries.
  if (typeof raw.q === "string" && raw.q.trim() !== "") out.q = raw.q.slice(0, 1000);
  return out;
}

/** The gateways' filter, one of the API's words. */
export interface GatewaysSearch extends Dates {
  filter?: Filter | undefined;
}

function gatewaysSearch(raw: Record<string, unknown>): GatewaysSearch {
  const out: GatewaysSearch = dates(raw);
  const f = FILTERS.find((x) => x === raw.filter);
  if (f && f !== "all") out.filter = f;
  return out;
}

const root = createRootRoute({
  validateSearch: dates,
  search: { middlewares: [retainSearchParams(["on", "known_at"])] },
  component: Shell,
  notFoundComponent: NotFound,
});

const horizon = createRoute({ getParentRoute: () => root, path: "/", component: HorizonView });
const devices = createRoute({
  getParentRoute: () => root,
  path: "/geraete",
  validateSearch: devicesSearch,
  component: DevicesView,
});
const findings = createRoute({
  getParentRoute: () => root,
  path: "/befunde",
  component: FindingsView,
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

const plans = createRoute({
  getParentRoute: () => root,
  path: "/plaene",
  component: PlansView,
});
const plan = createRoute({
  getParentRoute: () => root,
  path: "/plaene/$id",
  component: PlanView,
});

const lots = createRoute({
  getParentRoute: () => root,
  path: "/lose",
  component: LotsView,
});
const lot = createRoute({
  getParentRoute: () => root,
  path: "/lose/$id",
  component: LotView,
});

const gateways = createRoute({
  getParentRoute: () => root,
  path: "/gateways",
  validateSearch: gatewaysSearch,
  component: GatewaysView,
});

const importRoute = createRoute({
  getParentRoute: () => root,
  path: "/abgleich",
  component: ImportView,
});

export const router = createRouter({
  routeTree: root.addChildren([
    horizon,
    findings,
    devices,
    device,
    place,
    plans,
    plan,
    lots,
    lot,
    gateways,
    importRoute,
  ]),
  defaultPreload: "intent",
  scrollRestoration: true,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
