// The typed client: a path, parameter or field nameplated's document does not describe
// does not type-check (schema.ts is generated from it).

import createClient from "openapi-fetch";
import type { components, paths } from "./schema.ts";

export type Schemas = components["schemas"];

export const api = createClient<paths>({ baseUrl: "" });

/** A refusal or an outage (RFC 9457 problem+json): the service's code and German sentence. */
export class Problem extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

let today: string | undefined;
const listeners = new Set<() => void>();

/** The day the server answers for (its fixed demo day, or today in Berlin), once known. */
export const serverToday = {
  get: () => today,
  subscribe: (f: () => void) => {
    listeners.add(f);
    return () => listeners.delete(f);
  },
};

/** The answer, or a `Problem`. */
export async function read<T>(
  call: Promise<{ data?: T; error?: unknown; response: Response }>,
): Promise<T> {
  const { data, error, response } = await call;
  if (data !== undefined) {
    const day = (data as { as_of?: { today?: string } }).as_of?.today;
    if (day && day !== today) {
      today = day;
      for (const f of listeners) f();
    }
    return data;
  }
  const p = (error ?? {}) as Partial<Schemas["Problem"]>;
  throw new Problem(response.status, p.code ?? "unavailable", p.detail ?? "");
}
