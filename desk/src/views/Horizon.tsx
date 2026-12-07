// The Fristenhorizont: when each Bauart's Eichfristen end, year by year. Most end on
// 31 December (MessEV § 34), so a year is the planner's unit, and a Bauart's wave is
// what to smooth.

import { useQuery } from "@tanstack/react-query";
import { Link, useSearch } from "@tanstack/react-router";
import type { KeyboardEvent } from "react";
import { api, read, type Schemas } from "../api/client.ts";
import { Head, Pending, ScrollRegion } from "../design/parts.tsx";
import { count, day, share, year } from "../format/format.ts";
import { and, bauart, dueIn, overdue } from "../format/query.ts";
import { t } from "../i18n/de.ts";
import { FindingsStrip } from "./Findings.tsx";

/** One of six intensity steps; the number is always printed too. */
export function step(n: number, max: number): number {
  return n === 0 || max === 0 ? 0 : 1 + Math.floor((n * 6 - 1) / max);
}

/** Arrow keys move between the cells that open a list. */
function walk(e: KeyboardEvent<HTMLTableElement>) {
  const delta = { ArrowLeft: [0, -1], ArrowRight: [0, 1], ArrowUp: [-1, 0], ArrowDown: [1, 0] }[
    e.key
  ];
  const cell = (e.target as HTMLElement).closest("td");
  const body = e.currentTarget.tBodies[0];
  if (!delta || !cell || !body) return;
  const rows = [...body.rows];
  let r = rows.indexOf(cell.parentElement as HTMLTableRowElement);
  let c = cell.cellIndex;
  for (;;) {
    r += delta[0] ?? 0;
    c += delta[1] ?? 0;
    const next = rows[r]?.cells[c];
    if (!next) return;
    const link = next.querySelector("a");
    if (link) {
      e.preventDefault();
      link.focus();
      return;
    }
  }
}

export function HorizonView() {
  const { on } = useSearch({ strict: false });
  const q = useQuery({
    queryKey: ["horizon", on],
    queryFn: () => read(api.GET("/api/v1/horizon", { params: { query: { on } } })),
  });
  if (!q.data) return <Pending error={q.error} retry={() => q.refetch()} />;
  return <Horizon h={q.data} />;
}

export function Horizon({ h }: { h: Schemas["HorizonAnswer"] }) {
  const max = Math.max(0, ...h.rows.flatMap((r) => [r.overdue, ...r.due]));
  const first = h.years[0] ?? year(h.as_of.on);
  const peak = h.totals.peak;
  // The first year has begun: its column counts from the Stichtag on.
  const yearQuery = (y: number) => dueIn(y, y === year(h.as_of.on) ? h.as_of.on : undefined);
  return (
    <>
      <Head title={t.horizon.title} lead={t.horizon.lead(day(h.as_of.on))} />
      <FindingsStrip />
      <ul className="tiles">
        <li className="tile tone-bad">
          <Link to="/geraete" search={(p) => ({ ...p, q: overdue })}>
            <span className="tile-n">{count(h.totals.overdue)}</span>
            <span className="tile-l">
              <span className="icon" aria-hidden="true">
                ✕
              </span>
              {t.horizon.overdue}
            </span>
          </Link>
        </li>
        <li className="tile tone-warn">
          <Link to="/geraete" search={(p) => ({ ...p, q: yearQuery(first) })}>
            <span className="tile-n">{count(h.totals.due[0] ?? 0)}</span>
            <span className="tile-l">
              <span className="icon" aria-hidden="true">
                !
              </span>
              {t.horizon.endsIn(first)}
            </span>
          </Link>
        </li>
        <li className="tile">
          <div>
            <span className="tile-n">{count(h.totals.without)}</span>
            <span className="tile-l">{t.horizon.without}</span>
          </div>
        </li>
        <li className="tile">
          <div>
            <span className="tile-n">{count(h.totals.devices)}</span>
            <span className="tile-l">{t.horizon.devices}</span>
          </div>
        </li>
      </ul>
      {peak && (
        <p className="insight">
          {t.horizon.peak(peak.year, count(peak.devices), share(peak.devices, h.totals.devices))}
        </p>
      )}
      <ScrollRegion labelledBy="heat-caption">
        <table className="heat" onKeyDown={walk}>
          <caption id="heat-caption">{t.horizon.caption}</caption>
          <thead>
            <tr>
              <th scope="col">{t.horizon.bauart}</th>
              <th scope="col" className="past">
                {t.horizon.overdue}
              </th>
              {h.years.map((y) => (
                <th scope="col" key={y}>
                  {y}
                </th>
              ))}
              <th scope="col">{t.horizon.total}</th>
            </tr>
          </thead>
          <tbody>
            {h.rows.map((r) => (
              <tr key={r.bauart}>
                <th scope="row">
                  <span className="bauart">{r.designation}</span>
                  <span className="meta">
                    {r.flag}
                    {r.row ? ` · ${t.horizon.row(r.row)}` : ""}
                  </span>
                </th>
                <Cell
                  n={r.overdue}
                  max={max}
                  past
                  label={t.horizon.cellOverdue(r.designation, count(r.overdue))}
                  q={and(bauart(r.flag, r.designation), overdue)}
                />
                {h.years.map((y, i) => {
                  const n = r.due[i] ?? 0;
                  return (
                    <Cell
                      key={y}
                      n={n}
                      max={max}
                      label={t.horizon.cell(r.designation, count(n), y)}
                      q={and(bauart(r.flag, r.designation), yearQuery(y))}
                    />
                  );
                })}
                <td className="num total">{count(r.devices)}</td>
              </tr>
            ))}
          </tbody>
          <tfoot>
            <tr>
              <th scope="row">{t.horizon.all}</th>
              <td className="num past">{count(h.totals.overdue)}</td>
              {h.years.map((y, i) => (
                <td className="num" key={y}>
                  {count(h.totals.due[i] ?? 0)}
                </td>
              ))}
              <td className="num total">{count(h.totals.devices)}</td>
            </tr>
            {h.totals.planned.some((n) => n > 0) || h.totals.overdue_planned > 0 ? (
              <tr className="planned">
                <th scope="row">{t.plans.planned}</th>
                <td className="num past">
                  <PlannedLink n={h.totals.overdue_planned} q={and(overdue, "plan:ja")} />
                </td>
                {h.years.map((y, i) => (
                  <td className="num" key={y}>
                    <PlannedLink n={h.totals.planned[i] ?? 0} q={and(yearQuery(y), "plan:ja")} />
                  </td>
                ))}
                <td className="num total">
                  {count(h.totals.overdue_planned + h.totals.planned.reduce((a, b) => a + b, 0))}
                </td>
              </tr>
            ) : null}
          </tfoot>
        </table>
      </ScrollRegion>
      <p className="legend" aria-hidden="true">
        {t.horizon.less}
        {[1, 2, 3, 4, 5, 6].map((s) => (
          <span key={s} className={`swatch h${s}`} />
        ))}
        {t.horizon.more}
      </p>
    </>
  );
}

function PlannedLink({ n, q }: { n: number; q: string }) {
  return n === 0 ? (
    <span className="meta">0</span>
  ) : (
    <Link to="/geraete" search={(p) => ({ ...p, q })}>
      {count(n)}
    </Link>
  );
}

function Cell(props: { n: number; max: number; past?: boolean; label: string; q: string }) {
  const cls = `num h${step(props.n, props.max)}${props.past ? " past" : ""}`;
  return (
    <td className={cls}>
      {props.n === 0 ? (
        <span>·</span>
      ) : (
        <Link to="/geraete" search={(p) => ({ ...p, q: props.q })} aria-label={props.label}>
          {count(props.n)}
        </Link>
      )}
    </td>
  );
}
