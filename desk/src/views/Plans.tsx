// Pläne: drafts first, then committed by number, then withdrawn. A committed plan shows
// how many of its visits the register already counts as done.

import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { api, read, type Schemas } from "../api/client.ts";
import { Head, Pending } from "../design/parts.tsx";
import { count, instant, month } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Item = Schemas["PlanItem"];

export function PlansView() {
  const plans = useQuery({ queryKey: ["plans"], queryFn: () => read(api.GET("/api/v1/plans")) });
  if (!plans.data) return <Pending error={plans.error} retry={() => plans.refetch()} />;
  const groups = ["draft", "committed", "withdrawn"]
    .map((s) => [s, plans.data.items.filter((i) => i.state === s)] as const)
    .filter(([, items]) => items.length > 0);

  return (
    <>
      <div className="head-row">
        <Head title={t.plans.title} lead={t.plans.lead} />
        <Link to="/plaene/$id" params={{ id: "neu" }} className="button">
          {t.plans.new}
        </Link>
      </div>
      {groups.length === 0 ? (
        <div className="empty">
          <p className="empty-title">{t.plans.empty}</p>
          <p>{t.plans.emptyLead}</p>
          <Link to="/plaene/$id" params={{ id: "neu" }} className="button">
            {t.plans.new}
          </Link>
        </div>
      ) : (
        groups.map(([state, items]) => (
          <section key={state} aria-labelledby={`plans-${state}`}>
            <h2 id={`plans-${state}`}>{t.plans.groups[state]}</h2>
            <ul className="plan-list">
              {items.map((i) => (
                <PlanRow key={i.id} item={i} />
              ))}
            </ul>
          </section>
        ))
      )}
    </>
  );
}

function PlanRow({ item: i }: { item: Item }) {
  const done = i.visits ? (i.done ?? 0) / i.visits : 0;
  return (
    <li className={`plan-row state-${i.state}`}>
      <Link to="/plaene/$id" params={{ id: i.number ?? i.id }}>
        <span className="plan-number mono">{i.number ?? t.plans.draft}</span>
        <span className="plan-title">{i.title}</span>
        <span className="meta">
          {i.reason} · {t.plans.from(month(i.start))}
          {" · "}
          {i.committed_at && i.committed_by
            ? t.plans.committedBy(instant(i.committed_at), i.committed_by)
            : t.plans.changed(instant(i.changed_at))}
        </span>
        {i.visits != null && (
          <span className="plan-progress">
            <meter min={0} max={1} value={done} aria-hidden="true" />
            <span className="meta">{t.plans.progress(count(i.done ?? 0), count(i.visits))}</span>
          </span>
        )}
      </Link>
    </li>
  );
}
