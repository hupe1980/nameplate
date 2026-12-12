// Gateways: what imsys reports about each smart-meter gateway, beside the register. One
// row per gateway with its certificate, its last contact and the meters it hears; the
// filters are the gateway Befunde, each with how many it shows. A gateway the register does
// not know is listed by its identification, never hidden.

import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { api, read, type Schemas } from "../api/client.ts";
import { FindingMark, Head, Pending, ScrollRegion } from "../design/parts.tsx";
import { count, day, instant } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Row = Schemas["GatewayRow"];

/** The filters, in the order of the chips; the API's words. */
export const FILTERS = ["all", "unknown", "certificate", "silent", "foreign"] as const;
export type Filter = (typeof FILTERS)[number];

export function GatewaysView() {
  const { on, filter } = useSearch({ strict: false }) as { on?: string; filter?: Filter };
  const navigate = useNavigate();
  const q = useQuery({
    queryKey: ["gateways", on, filter],
    queryFn: () =>
      read(api.GET("/api/v1/gateways", { params: { query: { on, filter: filter ?? "all" } } })),
  });
  if (!q.data) return <Pending error={q.error} retry={() => q.refetch()} />;
  const g = q.data;
  return (
    <>
      <Head title={t.gateways.title} lead={t.gateways.lead(day(g.as_of.on))} />
      {g.counts.all === 0 ? (
        <div className="notice tone-info boxed" role="status">
          <p>
            <strong>{t.gateways.empty}</strong> {t.gateways.emptyLead}
          </p>
        </div>
      ) : (
        <>
          <ToggleButtonGroup
            className="chips"
            aria-label={t.gateways.filter}
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[filter ?? "all"]}
            onSelectionChange={(keys) => {
              const k = String([...keys][0] ?? "all");
              navigate({
                to: "/gateways",
                search: (s) => ({ ...s, filter: k === "all" ? undefined : (k as Filter) }),
              });
            }}
          >
            {FILTERS.map((f) => (
              <ToggleButton key={f} id={f} className="chip-toggle">
                {t.gateways.filters[f]} <span className="count">{count(g.counts[f])}</span>
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
          {g.items.length === 0 ? (
            <p className="meta">{t.gateways.none}</p>
          ) : (
            <ScrollRegion label={t.gateways.caption}>
              <table className="list">
                <caption className="sr">{t.gateways.caption}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t.gateways.head.gateway}</th>
                    <th scope="col">{t.gateways.head.place}</th>
                    <th scope="col">{t.gateways.head.edition}</th>
                    <th scope="col">{t.gateways.head.certificate}</th>
                    <th scope="col">{t.gateways.head.contact}</th>
                    <th scope="col" className="num">
                      {t.gateways.head.meters}
                    </th>
                    <th scope="col">{t.gateways.head.findings}</th>
                  </tr>
                </thead>
                <tbody>
                  {g.items.map((r) => (
                    <GatewayLine key={r.recipient} r={r} />
                  ))}
                </tbody>
              </table>
            </ScrollRegion>
          )}
        </>
      )}
    </>
  );
}

function GatewayLine({ r }: { r: Row }) {
  const foreign = r.meters.filter((m) => m.elsewhere).length;
  return (
    <tr className={r.active ? undefined : "muted"}>
      <th scope="row">
        {r.device ? (
          <Link to="/geraet/$key" params={{ key: r.device.id }} className="mono">
            {r.identification}
          </Link>
        ) : (
          <span className="mono">{r.identification}</span>
        )}
        <div className="meta">
          {r.device ? r.device.number : t.gateways.unknown}
          {!r.active && ` · ${t.gateways.retired}`}
        </div>
      </th>
      <td className="mono wrap">
        {r.place ? (
          <Link to="/platz/$key" params={{ key: r.place }}>
            {r.place}
          </Link>
        ) : (
          "–"
        )}
      </td>
      <td>{r.tr_edition}</td>
      <td>{instant(r.certificate_expires)}</td>
      <td>{r.last_contact ? instant(r.last_contact) : t.gateways.never}</td>
      <td className="num">{t.gateways.meters(count(r.meters.length), foreign)}</td>
      <td>
        {r.checks.length === 0
          ? "–"
          : r.checks.map((c) => (
              <span key={c}>
                <FindingMark code={c} />{" "}
              </span>
            ))}
      </td>
    </tr>
  );
}

/** A gateway's operating state on its device page: „Betrieb (imsys)". */
export function Operation({ g }: { g: Row }) {
  const read = g.read_at;
  return (
    <section className="card" aria-labelledby="operation">
      <h2 id="operation">{t.gateways.section}</h2>
      {!g.active && (
        <p className="notice tone-muted" role="status">
          <span className="icon" aria-hidden="true">
            ○
          </span>
          {t.gateways.retired}
        </p>
      )}
      <p className="meta">{read ? t.gateways.sectionLead(instant(read)) : t.gateways.noRead}</p>
      <dl className="facts">
        <dt>{t.gateways.edition}</dt>
        <dd>{g.tr_edition}</dd>
        <dt>{t.gateways.certificateEnds}</dt>
        <dd>{instant(g.certificate_expires)}</dd>
        <dt>{t.gateways.lastContact}</dt>
        <dd>{g.last_contact ? instant(g.last_contact) : t.gateways.never}</dd>
        {g.manufacturer && (
          <>
            <dt>{t.gateways.manufacturer}</dt>
            <dd>{g.manufacturer}</dd>
          </>
        )}
        {g.firmware && (
          <>
            <dt>{t.gateways.firmware}</dt>
            <dd className="mono">
              {g.firmware}
              {g.firmware_update && (
                <span className="meta">
                  {" "}
                  · {t.gateways.update}: {g.firmware_update}
                </span>
              )}
            </dd>
          </>
        )}
        {g.clock_synchronized != null && (
          <>
            <dt>{t.gateways.clock}</dt>
            <dd className={g.clock_synchronized ? undefined : "late"}>
              {g.clock_synchronized ? `✓ ${t.gateways.clockOk}` : `! ${t.gateways.clockOff}`}
            </dd>
          </>
        )}
        <dt>{t.gateways.revision}</dt>
        <dd>
          {g.revision} <span className="meta">· {instant(g.received_at)}</span>
        </dd>
      </dl>
      <h3>{t.gateways.heard}</h3>
      {g.meters.length === 0 ? (
        <p className="meta">{t.gateways.heardNone}</p>
      ) : (
        <ScrollRegion label={t.gateways.heard}>
          <table className="list">
            <thead>
              <tr>
                <th scope="col">{t.gateways.heardHead.meter}</th>
                <th scope="col">{t.gateways.heardHead.seen}</th>
                <th scope="col">{t.gateways.heardHead.register}</th>
              </tr>
            </thead>
            <tbody>
              {g.meters.map((m) => (
                <tr key={m.identification}>
                  <th scope="row" className="mono">
                    {m.device ? (
                      <Link to="/geraet/$key" params={{ key: m.device.id }}>
                        {m.identification}
                      </Link>
                    ) : (
                      m.identification
                    )}
                  </th>
                  <td>{instant(m.last_seen)}</td>
                  <td>
                    {!m.device ? (
                      <span className="meta">{t.gateways.notInRegister}</span>
                    ) : m.place ? (
                      <>
                        <Link to="/platz/$key" params={{ key: m.place }} className="mono">
                          {m.place}
                        </Link>
                        {m.elsewhere && (
                          <>
                            {" "}
                            <FindingMark code="gateway-foreign-meter" />
                          </>
                        )}
                      </>
                    ) : (
                      <span className="meta">{t.gateways.inStock}</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollRegion>
      )}
      <p>
        <Link to="/gateways" className="button quiet">
          {t.gateways.all} →
        </Link>
      </p>
    </section>
  );
}
