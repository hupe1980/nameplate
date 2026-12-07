// Lose: the candidate lots a Stichprobe could save, as a countdown. Savable lots first, by
// the latest day their tests may begin; then those that need an exchange. The Bundesland
// and the exchanges per working day are the planner's, kept in this browser.

import { useQuery } from "@tanstack/react-query";
import { Link, useSearch } from "@tanstack/react-router";
import { useState } from "react";
import { Input, Label, NumberField, Text } from "react-aria-components";
import { api, read, type Schemas } from "../api/client.ts";
import { Head, Pending, ScrollRegion } from "../design/parts.tsx";
import { count, day } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Line = Schemas["LotLine"];

const SETUP = "nameplate.lots";

/** Where the planner works and how fast the field exchanges: kept in this browser. */
export interface Setup {
  land: string;
  capacity: number;
}

function stored(): Setup | null {
  try {
    const s = JSON.parse(localStorage.getItem(SETUP) ?? "null") as Partial<Setup> | null;
    if (s && typeof s.land === "string" && s.land in t.lands && Number.isInteger(s.capacity)) {
      return { land: s.land, capacity: s.capacity as number };
    }
  } catch {
    // A broken entry is asked for again.
  }
  return null;
}

/** The setup, and how to change it. */
export function useSetup(): [Setup | null, (s: Setup) => void] {
  const [setup, set] = useState(stored);
  return [
    setup,
    (s) => {
      localStorage.setItem(SETUP, JSON.stringify(s));
      set(s);
    },
  ];
}

/** Bundesland and exchanges per working day: asked once, changeable on every lot page. */
export function SetupFields(props: { setup: Setup | null; onChange: (s: Setup) => void }) {
  const land = props.setup?.land ?? "";
  const capacity = props.setup?.capacity ?? 60;
  return (
    <div className="field-row lot-setup">
      <div className="field">
        <label htmlFor="lot-land" className="react-aria-Label">
          {t.lots.land}
        </label>
        <select
          id="lot-land"
          className="react-aria-Input"
          value={land}
          aria-describedby="lot-land-hint"
          onChange={(e) => props.onChange({ land: e.target.value, capacity })}
        >
          <option value="" disabled>
            {t.lots.landPick}
          </option>
          {Object.entries(t.lands).map(([code, name]) => (
            <option key={code} value={code}>
              {name}
            </option>
          ))}
        </select>
        <span id="lot-land-hint" className="meta">
          {t.lots.landHint}
        </span>
      </div>
      <NumberField
        className="field"
        value={capacity}
        minValue={1}
        maxValue={100_000}
        isDisabled={land === ""}
        onChange={(c) => land && props.onChange({ land, capacity: Number.isNaN(c) ? 1 : c })}
      >
        <Label>{t.lots.capacity}</Label>
        <Input />
        <Text slot="description" className="meta">
          {t.lots.capacityHint}
        </Text>
      </NumberField>
    </div>
  );
}

/** A verdict: word, mark and tint, never colour alone. */
export function Verdict({ line }: { line: Line }) {
  const v = line.verdict ?? "not-sampleable";
  return (
    <span className={`badge tone-${t.lots.verdictTone[v]}`} title={line.verdict_text}>
      <span className="icon" aria-hidden="true">
        {t.lots.verdictMark[v]}
      </span>
      {line.verdict ? t.lots.verdict[v] : line.verdict_text}
    </span>
  );
}

/** The latest safe start and how far it is. */
export function Countdown({ line }: { line: Line }) {
  if (!line.safe_start) return <span className="meta">–</span>;
  const n = line.days_left ?? 0;
  return (
    <span className={n < 0 ? "late" : undefined}>
      {day(line.safe_start)} <span className="meta">· {t.lots.left(n)}</span>
    </span>
  );
}

export function LotsView() {
  const { on } = useSearch({ strict: false });
  const [setup, change] = useSetup();
  const lots = useQuery({
    queryKey: ["lots", on, setup],
    queryFn: () =>
      read(
        api.GET("/api/v1/lots", {
          params: { query: { on, land: setup?.land, capacity: setup?.capacity } },
        }),
      ),
    enabled: setup !== null,
  });

  return (
    <>
      <Head title={t.lots.title} lead={t.lots.lead} />
      {setup === null && (
        <div className="notice tone-info boxed">
          <p>
            <strong>{t.lots.setup}</strong> {t.lots.setupLead}
          </p>
        </div>
      )}
      <SetupFields setup={setup} onChange={change} />
      {setup !== null &&
        (lots.data ? (
          <LotList list={lots.data} />
        ) : (
          <Pending error={lots.error} retry={() => lots.refetch()} />
        ))}
    </>
  );
}

function LotList({ list }: { list: Schemas["LotList"] }) {
  const groups = [
    ["savable", list.lots.filter((l) => l.verdict === "savable")],
    ["lost", list.lots.filter((l) => l.verdict !== "savable")],
  ] as const;
  return (
    <>
      <p className="decision">{list.decision}</p>
      {list.lots.length === 0 && (
        <div className="empty">
          <p className="empty-title">{t.lots.empty}</p>
          <p>{t.lots.emptyLead}</p>
        </div>
      )}
      {groups
        .filter(([, lots]) => lots.length > 0)
        .map(([group, lots]) => (
          <section key={group} aria-labelledby={`lots-${group}`}>
            <h2 id={`lots-${group}`}>
              {t.lots.groups[group]} <span className="meta">· {count(lots.length)}</span>
            </h2>
            <ScrollRegion labelledBy={`lots-${group}`}>
              <table className="list lots">
                <caption className="sr">{t.lots.caption}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t.lots.head.bauart}</th>
                    <th scope="col">{t.lots.head.end}</th>
                    <th scope="col" className="num">
                      {t.lots.head.devices}
                    </th>
                    <th scope="col">{t.lots.head.category}</th>
                    <th scope="col">{t.lots.head.verdict}</th>
                    <th scope="col">{t.lots.head.safe}</th>
                    <th scope="col">{t.lots.head.best}</th>
                  </tr>
                </thead>
                <tbody>
                  {lots.map((l) => (
                    <tr key={l.id}>
                      <th scope="row">
                        <Link to="/lose/$id" params={{ id: l.id }} search={(s) => s}>
                          {l.flag} {l.designation}
                        </Link>
                        {l.prior_years > 0 && (
                          <span className="meta">{t.lots.prior_years(l.prior_years)}</span>
                        )}
                      </th>
                      <td>{day(l.last_day)}</td>
                      <td className="num">{count(l.size)}</td>
                      <td>{l.category}</td>
                      <td>
                        <Verdict line={l} />
                      </td>
                      <td>
                        <Countdown line={l} />
                      </td>
                      <td>
                        {l.best ? (
                          <>
                            {day(l.best.from)}–{day(l.best.to)}{" "}
                            <span className="meta extended">
                              {t.lots.to(day(l.best.extended_to))}
                            </span>
                          </>
                        ) : (
                          <span className="meta">–</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </ScrollRegion>
          </section>
        ))}
      {list.without > 0 && <p className="meta">{t.lots.without(count(list.without))}</p>}
    </>
  );
}
