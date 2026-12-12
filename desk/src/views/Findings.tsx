// The Befunde: every check, gravest first, each with how many it finds, since when, the
// rule that makes it a Befund and the first thing to do. A check that finds nothing is
// listed too, so the page says what was looked for. Nothing here is closed or hidden: a
// Befund ends when the facts that cause it change.

import { useQuery } from "@tanstack/react-query";
import { Link, useSearch } from "@tanstack/react-router";
import { Button, Disclosure, DisclosurePanel, Heading } from "react-aria-components";
import { api, read, type Schemas } from "../api/client.ts";
import { Head, Pending, SeverityBadge } from "../design/parts.tsx";
import { count, day } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Check = Schemas["FindingCheck"];

export function useFindings() {
  const { on } = useSearch({ strict: false });
  return useQuery({
    queryKey: ["findings", on],
    queryFn: () => read(api.GET("/api/v1/findings", { params: { query: { on } } })),
  });
}

export function FindingsView() {
  const q = useFindings();
  if (!q.data) return <Pending error={q.error} retry={() => q.refetch()} />;
  const f = q.data;
  return (
    <>
      <Head title={t.findings.title} lead={t.findings.lead(day(f.as_of.on))} />
      {f.total === 0 && (
        <p className="notice tone-good" role="status">
          <span className="icon" aria-hidden="true">
            ✓
          </span>
          {t.findings.clean(f.checks.length)}
        </p>
      )}
      <ol className="inbox">
        {f.checks.map((c) => (
          <CheckCard key={c.code} c={c} />
        ))}
      </ol>
    </>
  );
}

function size(c: Check): string {
  if (c.subject === "gateway") return t.findings.gateways(count(c.subjects));
  return c.subject === "bauart"
    ? t.findings.bauarten(count(c.subjects), count(c.devices))
    : t.findings.devices(count(c.devices));
}

function CheckCard({ c }: { c: Check }) {
  const id = `check-${c.code}`;
  const zero = c.subjects === 0;
  return (
    <li className={`check${zero ? " zero" : ""}`}>
      <div className="check-head">
        {zero ? (
          <span className="badge tone-muted">
            <span className="icon" aria-hidden="true">
              ○
            </span>
            {t.findings.none}
          </span>
        ) : (
          <SeverityBadge severity={c.severity} />
        )}
        <h2 id={id} className="check-title">
          {c.title}
        </h2>
        {!zero && (
          <p className="check-n">
            <span className="n">{size(c)}</span>
            {c.since && <span className="meta"> · {t.findings.since(day(c.since))}</span>}
          </p>
        )}
      </div>
      {!zero && (
        <>
          <p className="check-action">
            <strong>{t.findings.next}:</strong> {c.action}
          </p>
          {c.oldest.length > 0 && (
            <div className="check-oldest">
              <h3>{t.findings.oldest}</h3>
              <ul>
                {c.oldest.map((s) => (
                  <li key={s.device ?? s.bauart ?? s.gateway ?? s.label}>
                    {s.device ? (
                      <Link to="/geraet/$key" params={{ key: s.device }} className="mono">
                        {s.label}
                      </Link>
                    ) : s.gateway ? (
                      <Link
                        to="/gateways"
                        search={(p) => ({ ...p, filter: "unknown" })}
                        className="mono"
                      >
                        {s.label}
                      </Link>
                    ) : (
                      <span>{s.label}</span>
                    )}
                    <span className="meta">
                      {" "}
                      · {s.detail}
                      {s.since ? ` · ${t.findings.since(day(s.since))}` : ""}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </>
      )}
      <div className="check-foot">
        <Disclosure className="react-aria-Disclosure rule">
          <Heading>
            <Button slot="trigger">
              {t.findings.rule}: {c.rule.reference}
            </Button>
          </Heading>
          <DisclosurePanel>
            <blockquote lang="de">{c.rule.wording}</blockquote>
          </DisclosurePanel>
        </Disclosure>
        {c.subject === "gateway" ? (
          <Link
            to="/gateways"
            search={(p) => ({ ...p, filter: "unknown" })}
            className="button quiet"
          >
            {t.findings.showGateways}
          </Link>
        ) : (
          <Link to="/geraete" search={(p) => ({ ...p, q: c.query })} className="button quiet">
            {zero ? t.findings.showNone : t.findings.show(count(c.devices))}
            <span className="mono query-text">{c.query}</span>
          </Link>
        )}
      </div>
    </li>
  );
}

/** The gravest Befunde in one line each, for the Horizont: at most three, none when clean. */
export function FindingsStrip() {
  const q = useFindings();
  const open = q.data?.checks.filter((c) => c.subjects > 0).slice(0, 3) ?? [];
  if (open.length === 0) return null;
  return (
    <section className="strip" aria-labelledby="strip">
      <h2 id="strip" className="sr">
        {t.findings.summary}
      </h2>
      <ul>
        {open.map((c) => (
          <li key={c.code} className={`tone-${t.findings.tone[c.severity] ?? "muted"}`}>
            <Link to="/geraete" search={(p) => ({ ...p, q: c.query })} className="strip-link">
              <span className="icon" aria-hidden="true">
                {t.findings.mark[c.severity]}
              </span>
              <span className="n">{count(c.devices)}</span> {c.title}
            </Link>
          </li>
        ))}
        <li>
          <Link to="/befunde" className="strip-link strip-all">
            {t.findings.all} →
          </Link>
        </li>
      </ul>
    </section>
  );
}
