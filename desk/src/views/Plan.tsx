// One plan. A draft is a form with its schedule beside it, computed by nameplated as you
// type and saved only when you say so; a committed plan shows its waves, how many visits
// the register already counts as done, what comes next, and its Aufträge.

import { parseDate } from "@internationalized/date";
import { useMutation, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useState, useSyncExternalStore } from "react";
import {
  Button,
  Disclosure,
  DisclosurePanel,
  Form,
  Heading,
  Input,
  Label,
  NumberField,
  Radio,
  RadioGroup,
  Switch,
  Tag,
  TagGroup,
  TagList,
  Text,
  TextField,
} from "react-aria-components";
import { api, Problem, read, type Schemas, serverToday } from "../api/client.ts";
import { queries } from "../app/query.ts";
import { Picker } from "../app/TimeBar.tsx";
import { Head, Pending, ScrollRegion } from "../design/parts.tsx";
import { count, day, instant, month, monthShort } from "../format/format.ts";
import { without } from "../format/query.ts";
import { t } from "../i18n/de.ts";
import { PlanWork } from "./PlanWork.tsx";

type PlanAnswer = Schemas["PlanAnswer"];
type Settings = Schemas["PlanInput"];
type Schedule = Schemas["ScheduleAnswer"];

const route = getRouteApi("/plaene/$id");
const HANDLE = "nameplate.handle";
const REASONS = ["turnuswechsel", "imsys", "fernauslesung", "wartung"] as const;

export function PlanView() {
  const { id } = route.useParams();
  const plan = useQuery({
    queryKey: ["plan", id],
    queryFn: () => read(api.GET("/api/v1/plans/{id}", { params: { path: { id } } })),
    enabled: id !== "neu",
  });
  if (id === "neu") return <Draft key="neu" />;
  if (!plan.data) return <Pending error={plan.error} retry={() => plan.refetch()} />;
  return plan.data.state === "draft" ? (
    <Draft key={plan.data.id} plan={plan.data} />
  ) : (
    <Committed plan={plan.data} />
  );
}

/** The month after the server's today: a plan's first month by default. */
function nextMonth(today: string | undefined): string {
  const [y, m] = (today ?? "2027-01-01").split("-").map((x) => Number.parseInt(x, 10));
  const n = (y ?? 2027) * 12 + (m ?? 1);
  return `${Math.floor(n / 12)}-${String((n % 12) + 1).padStart(2, "0")}`;
}

function inputOf(p: PlanAnswer): Settings {
  const s = p.settings;
  return {
    title: s.title,
    reason: s.reason,
    scope: s.scope,
    start: s.start,
    capacity: s.capacity,
    compare: s.compare ?? null,
    bundle: s.bundle,
    target: s.target ?? null,
    notice: s.notice ?? null,
  };
}

/** `v`, once it has stopped changing for a moment. */
function useSettled<T>(v: T, ms = 350): T {
  const [settled, set] = useState(v);
  useEffect(() => {
    const timer = setTimeout(() => set(v), ms);
    return () => clearTimeout(timer);
  }, [v, ms]);
  return settled;
}

function Draft({ plan }: { plan?: PlanAnswer }) {
  const navigate = useNavigate();
  const today = useSyncExternalStore(serverToday.subscribe, serverToday.get);
  const saved = plan ? inputOf(plan) : undefined;
  const [input, setInput] = useState<Settings>(
    () =>
      saved ?? {
        title: "",
        reason: "turnuswechsel",
        scope: "",
        start: nextMonth(today),
        capacity: 400,
        compare: null,
        bundle: true,
        target: null,
        notice: null,
      },
  );
  const set = (patch: Partial<Settings>) => setInput((i) => ({ ...i, ...patch }));
  const dirty = JSON.stringify(input) !== JSON.stringify(saved);

  // The preview needs no title; a placeholder keeps it from refusing one not typed yet.
  const asked = useSettled({ ...input, title: input.title.trim() || "Vorschau" });
  const preview = useQuery({
    queryKey: ["plan-preview", asked],
    queryFn: () => read(api.POST("/api/v1/plans/preview", { body: asked })),
    retry: false,
  });
  const save = useMutation({
    mutationFn: (body: Settings) =>
      plan
        ? read(api.PUT("/api/v1/plans/{id}", { params: { path: { id: plan.id } }, body }))
        : read(api.POST("/api/v1/plans", { body })),
    onSuccess: (p) => {
      queries.invalidateQueries({ queryKey: ["plans"] });
      queries.setQueryData(["plan", p.id], p);
      navigate({ to: "/plaene/$id", params: { id: p.id }, search: (s) => s, replace: true });
    },
  });
  const remove = useMutation({
    mutationFn: (id: string) =>
      read(api.DELETE("/api/v1/plans/{id}", { params: { path: { id } } })),
    onSuccess: () => {
      queries.invalidateQueries({ queryKey: ["plans"] });
      navigate({ to: "/plaene", search: (s) => s });
    },
  });

  const failed = save.error ?? preview.error;
  const problem = failed instanceof Problem ? failed : null;
  const err = (field: string) => (problem?.field === field ? problem.message : undefined);
  const schedule = preview.data;

  return (
    <>
      <Head
        kicker={t.plans.title}
        title={plan ? plan.settings.title : t.plans.new}
        lead={plan ? t.plans.changed(instant(plan.changed_at)) : t.plans.lead}
      />
      <div className="plan-grid">
        <Form
          className="plan-form card"
          validationBehavior="aria"
          validationErrors={problem?.field ? { [problem.field]: problem.message } : {}}
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate({ ...input, title: input.title.trim() });
          }}
        >
          <TextField
            className="field"
            name="title"
            value={input.title}
            onChange={(title) => set({ title })}
            isRequired
            maxLength={120}
            isInvalid={!!err("title")}
          >
            <Label>{t.plans.form.title}</Label>
            <Input />
            <FieldError text={err("title")} />
          </TextField>
          <RadioGroup
            className="field reasons"
            value={input.reason}
            onChange={(reason) => set({ reason })}
            orientation="horizontal"
          >
            <Label>{t.plans.form.reason}</Label>
            {REASONS.map((r) => (
              <Radio key={r} value={r} className="chip-radio">
                {t.plans.form.reasons[r]}
              </Radio>
            ))}
          </RadioGroup>
          <TextField
            className="field"
            name="scope"
            value={input.scope}
            onChange={(scope) => set({ scope })}
            isInvalid={!!err("scope")}
          >
            <Label>{t.plans.form.scope}</Label>
            <Input
              className="react-aria-Input mono"
              placeholder={t.devices.placeholder}
              spellCheck={false}
            />
            <Text slot="description" className="meta">
              {t.plans.form.scopeHint}{" "}
              {input.scope.trim() !== "" && (
                <Link to="/geraete" search={(p) => ({ ...p, q: `${input.scope} ist:eingebaut` })}>
                  {t.devices.title}
                </Link>
              )}
            </Text>
            <FieldError text={err("scope")} />
          </TextField>
          <ScopeChips scope={asked.scope} set={(scope) => set({ scope })} />
          <div className="field-row">
            <TextField
              className="field"
              name="start"
              value={input.start}
              onChange={(start) => set({ start })}
              isInvalid={!!err("start")}
            >
              <Label>{t.plans.form.start}</Label>
              <Input
                className="react-aria-Input mono"
                inputMode="numeric"
                placeholder={t.plans.form.startHint}
              />
              <FieldError text={err("start")} />
            </TextField>
            <NumberField
              className="field"
              name="capacity"
              value={input.capacity}
              onChange={(capacity) => set({ capacity: Number.isNaN(capacity) ? 1 : capacity })}
              minValue={1}
              maxValue={100_000}
              isInvalid={!!err("capacity")}
            >
              <Label>{t.plans.form.capacity}</Label>
              <Input />
              <FieldError text={err("capacity")} />
            </NumberField>
            <NumberField
              className="field"
              name="compare"
              value={input.compare ?? Number.NaN}
              onChange={(c) => set({ compare: Number.isNaN(c) ? null : c })}
              minValue={1}
              maxValue={100_000}
            >
              <Label>{t.plans.form.compare}</Label>
              <Input />
              <Text slot="description" className="meta">
                {t.plans.form.compareHint}
              </Text>
            </NumberField>
          </div>
          <Switch isSelected={input.bundle ?? true} onChange={(bundle) => set({ bundle })}>
            <span className="indicator" aria-hidden="true" />
            <span>
              {t.plans.form.bundle}
              <span className="meta"> · {t.plans.form.bundleHint}</span>
            </span>
          </Switch>
          <div className="field-row">
            <Picker
              label={t.plans.form.target}
              value={input.target ? parseDate(input.target) : null}
              onChange={(v) => set({ target: v ? v.toString() : null })}
            />
            {input.reason === "imsys" && (
              <Picker
                label={t.plans.form.notice}
                value={input.notice ? parseDate(input.notice) : null}
                onChange={(v) => set({ notice: v ? v.toString() : null })}
              />
            )}
          </div>
          <p className="meta">
            {input.reason === "imsys" ? t.plans.form.noticeHint : t.plans.form.targetHint}
          </p>
          {err("notice") && <p className="field-error">{err("notice")}</p>}
          {err("target") && <p className="field-error">{err("target")}</p>}
          <div className="actions">
            <Button
              type="submit"
              className="button"
              isDisabled={save.isPending || (!!plan && !dirty)}
            >
              {plan ? t.plans.form.saveChanges : t.plans.form.save}
            </Button>
            {plan && (
              <Button
                className="button quiet"
                isDisabled={remove.isPending}
                onPress={() => remove.mutate(plan.id)}
              >
                {t.plans.form.delete}
              </Button>
            )}
          </div>
        </Form>
        <section
          className="plan-preview"
          aria-labelledby="preview-title"
          aria-busy={preview.isFetching}
        >
          <h2 id="preview-title">{t.plans.preview}</h2>
          <p className="meta" role="status">
            {preview.isFetching ? t.plans.computing : t.plans.previewLead}
          </p>
          {problem && !problem.field && <p className="notice tone-bad boxed">{problem.message}</p>}
          {schedule && (
            <ScheduleView
              schedule={schedule}
              capacity={asked.capacity}
              bundle={asked.bundle ?? true}
              take={(bundle, capacity) => set({ bundle, capacity })}
            />
          )}
          {plan && <CommitBox plan={plan} dirty={dirty} />}
        </section>
      </div>
    </>
  );
}

/** The scope as nameplated reads it, one removable chip per condition. */
function ScopeChips({ scope, set }: { scope: string; set: (scope: string) => void }) {
  const parsed = useQuery({
    queryKey: ["scope-terms", scope],
    queryFn: () => read(api.GET("/api/v1/devices", { params: { query: { q: scope, limit: 1 } } })),
    enabled: scope.trim() !== "",
    retry: false,
  });
  const terms = parsed.data?.terms ?? [];
  if (scope.trim() === "" || terms.length === 0) return null;
  return (
    <TagGroup
      className="react-aria-TagGroup chips"
      aria-label={t.devices.terms}
      onRemove={(keys) => set(without(terms, Number([...keys][0])))}
    >
      <TagList items={terms.map((term, i) => ({ id: i, term }))}>
        {({ id, term }) => (
          <Tag
            id={id}
            textValue={term.label}
            className={term.negated ? "react-aria-Tag not" : "react-aria-Tag"}
          >
            {term.label}
            <Button slot="remove" aria-label={t.devices.removeTerm(term.label)}>
              ✕
            </Button>
          </Tag>
        )}
      </TagList>
    </TagGroup>
  );
}

function FieldError({ text }: { text: string | undefined }) {
  return text ? (
    <Text slot="errorMessage" className="field-error">
      {text}
    </Text>
  ) : null;
}

function Figures({ f }: { f: Schemas["FiguresAnswer"] }) {
  return (
    <ul className="tiles compact">
      <li className="tile">
        <div>
          <span className="tile-n">{count(f.members)}</span>
          <span className="tile-l">{t.plans.figures.members}</span>
        </div>
      </li>
      <li className="tile">
        <div>
          <span className="tile-n">{count(f.visits)}</span>
          <span className="tile-l">{t.plans.figures.visits}</span>
        </div>
      </li>
      <li className="tile">
        <div>
          <span className="tile-n">{count(f.months_used)}</span>
          <span className="tile-l">{t.plans.figures.months}</span>
        </div>
      </li>
      <li className={`tile${f.late > 0 ? " tone-bad" : ""}`}>
        <div>
          <span className="tile-n">{count(f.late)}</span>
          <span className="tile-l">
            {f.late > 0 && (
              <span className="icon" aria-hidden="true">
                ▲
              </span>
            )}
            {t.plans.figures.late}
            {f.largest_risk_days != null &&
              ` · ${t.plans.figures.largest(count(f.largest_risk_days))}`}
          </span>
        </div>
      </li>
    </ul>
  );
}

function ScheduleView(props: {
  schedule: Schedule;
  capacity: number;
  bundle: boolean;
  take: (bundle: boolean, capacity: number) => void;
}) {
  const s = props.schedule;
  return (
    <>
      <Figures f={s.figures} />
      {s.figures.unfit > 0 && (
        <p className="notice tone-bad boxed">{t.plans.figures.unfit(count(s.figures.unfit))}</p>
      )}
      {s.rule && (
        <blockquote className="rule">
          <p className="meta">{s.rule.reference}</p>
          <p>{s.rule.wording}</p>
        </blockquote>
      )}
      <MonthBars months={s.months} capacity={props.capacity} />
      <h3>{t.plans.scenarios}</h3>
      <p className="meta">{t.plans.scenariosLead}</p>
      <ScrollRegion label={t.plans.scenarios}>
        <table className="list">
          <thead>
            <tr>
              <th scope="col">{t.plans.scenarioHead.what}</th>
              <th scope="col" className="num">
                {t.plans.scenarioHead.visits}
              </th>
              <th scope="col" className="num">
                {t.plans.scenarioHead.months}
              </th>
              <th scope="col" className="num">
                {t.plans.scenarioHead.late}
              </th>
              <th scope="col">
                <span className="sr">{t.plans.take}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {s.scenarios.map((x) => {
              const current = x.bundle === props.bundle && x.capacity === props.capacity;
              return (
                <tr key={x.label}>
                  <th scope="row">{x.label}</th>
                  <td className="num">{count(x.visits)}</td>
                  <td className="num">{count(x.months_used)}</td>
                  <td className={`num${x.late > 0 ? " late" : ""}`}>{count(x.late)}</td>
                  <td>
                    {current ? (
                      <span className="meta">{t.plans.taken}</span>
                    ) : (
                      <Button
                        className="button quiet"
                        onPress={() => props.take(x.bundle, x.capacity)}
                      >
                        {t.plans.take}
                      </Button>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </ScrollRegion>
      <h3>{t.plans.lateTitle}</h3>
      {s.late_members.length === 0 ? (
        <p className="meta">{t.plans.allInTime}</p>
      ) : (
        <>
          <p className="meta">{t.plans.lateLead}</p>
          <ScrollRegion label={t.plans.lateTitle}>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">{t.plans.lateHead.device}</th>
                  <th scope="col">{t.plans.lateHead.deadline}</th>
                  <th scope="col">{t.plans.lateHead.month}</th>
                  <th scope="col" className="num">
                    {t.plans.lateHead.risk}
                  </th>
                </tr>
              </thead>
              <tbody>
                {s.late_members.map((l) => (
                  <tr key={l.device}>
                    <td>
                      <Link
                        to="/geraet/$key"
                        params={{ key: l.device }}
                        search={(p) => p}
                        className="mono"
                      >
                        {l.number}
                      </Link>
                    </td>
                    <td>{day(l.deadline)}</td>
                    <td>{l.month ? month(l.month) : t.plans.noMonth}</td>
                    <td className="num late">{l.risk_days != null ? count(l.risk_days) : "–"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
        </>
      )}
    </>
  );
}

/** Visits per month as bars against the capacity line; a month with late devices is marked. */
function MonthBars(props: { months: Schedule["months"]; capacity: number }) {
  const top = Math.max(props.capacity, ...props.months.map((m) => m.visits), 1) * 1.15;
  if (props.months.length === 0) return null;
  return (
    <figure className="bars-figure">
      <figcaption className="meta">{t.plans.chartCaption(count(props.capacity))}</figcaption>
      <ScrollRegion label={t.plans.chart}>
        <ol className="bars" style={{ "--cap": props.capacity / top } as React.CSSProperties}>
          {props.months.map((m) => (
            <li
              key={m.month}
              className={m.late > 0 ? "late" : undefined}
              aria-label={t.plans.month(
                month(m.month),
                count(m.visits),
                count(m.devices),
                m.late > 0 ? t.plans.lateIn(count(m.late)) : "",
              )}
            >
              <span
                className="bar"
                style={{ height: `${(m.visits / top) * 100}%` }}
                aria-hidden="true"
              />
              <span className="bar-label" aria-hidden="true">
                {monthShort(m.month)}
              </span>
            </li>
          ))}
        </ol>
      </ScrollRegion>
      <p className="legend meta" aria-hidden="true">
        <span className="cap-key" /> {t.plans.capacityLine(count(props.capacity))}
      </p>
    </figure>
  );
}

function CommitBox({ plan, dirty }: { plan: PlanAnswer; dirty: boolean }) {
  const navigate = useNavigate();
  const [by, setBy] = useState(() => (localStorage.getItem(HANDLE) ?? "").slice(0, 16));
  const commit = useMutation({
    mutationFn: () =>
      read(
        api.POST("/api/v1/plans/{id}/commit", { params: { path: { id: plan.id } }, body: { by } }),
      ),
    onSuccess: (p) => {
      localStorage.setItem(HANDLE, by);
      queries.invalidateQueries();
      navigate({ to: "/plaene/$id", params: { id: p.number ?? p.id }, search: (s) => s });
    },
  });
  return (
    <section className="plan-commit card" aria-labelledby="commit-title">
      <h3 id="commit-title">{t.plans.commit}</h3>
      <p>{t.plans.commitLead}</p>
      <Form
        className="commit-form"
        onSubmit={(e) => {
          e.preventDefault();
          commit.mutate();
        }}
      >
        <TextField className="field" value={by} onChange={setBy} isRequired maxLength={16}>
          <Label>{t.plans.sign}</Label>
          <Input />
          <Text slot="description" className="meta">
            {t.plans.signHint}
          </Text>
        </TextField>
        <Button
          type="submit"
          className="button"
          isDisabled={dirty || commit.isPending || by.trim() === ""}
        >
          {commit.isPending ? t.plans.committing : t.plans.commit}
        </Button>
      </Form>
      {dirty && <p className="meta">{t.plans.unsaved}</p>}
      {commit.error && (
        <p className="notice tone-bad boxed" role="alert">
          {commit.error.message}
        </p>
      )}
    </section>
  );
}

function Committed({ plan }: { plan: PlanAnswer }) {
  const p = plan.progress;
  const name = plan.number ?? "";
  const late = p?.waves.reduce((n, w) => n + w.late, 0) ?? 0;
  return (
    <>
      <Head
        kicker={`${t.plans.title} · ${t.plans.state[plan.state]}`}
        title={
          <>
            <span className="mono">{name}</span> {plan.settings.title}
          </>
        }
        lead={
          <>
            {plan.settings.reason_label} ·{" "}
            <span className="mono">{plan.settings.scope || "–"}</span> ·{" "}
            {t.plans.from(month(plan.settings.start))}
            {plan.committed_at && plan.committed_by && (
              <> · {t.plans.committedBy(instant(plan.committed_at), plan.committed_by)}</>
            )}
          </>
        }
      />
      {plan.state === "withdrawn" && plan.withdrawn_why && (
        <p className="notice tone-info boxed">
          {t.plans.withdrawnBy(instant(plan.withdrawn_at), plan.withdrawn_by ?? "")}.{" "}
          {t.plans.withdrawn(plan.withdrawn_why)}
        </p>
      )}
      {p && (
        <>
          <ul className="tiles">
            <li className="tile">
              <div>
                <span className="tile-n">
                  {count(p.done)} / {count(p.visits)}
                </span>
                <span className="tile-l">{t.plans.figures.visits}</span>
              </div>
            </li>
            <li className="tile">
              <Link to="/geraete" search={(s) => ({ ...s, q: `plan:${name}` })}>
                <span className="tile-n">
                  {count(p.done_members)} / {count(p.members)}
                </span>
                <span className="tile-l">{t.plans.figures.members}</span>
              </Link>
            </li>
            <li className={`tile${late > 0 ? " tone-bad" : ""}`}>
              <Link to="/geraete" search={(s) => ({ ...s, q: `plan:${name} befund:nach-frist` })}>
                <span className="tile-n">{count(late)}</span>
                <span className="tile-l">{t.plans.lateOf}</span>
              </Link>
            </li>
          </ul>
          <Burndown points={p.burndown} total={p.visits} />
          <h2 id="waves">{t.plans.waves}</h2>
          <ScrollRegion labelledBy="waves">
            <table className="list">
              <caption className="sr">{t.plans.wavesCaption}</caption>
              <thead>
                <tr>
                  <th scope="col">{t.plans.wavesHead.month}</th>
                  <th scope="col" className="num">
                    {t.plans.wavesHead.visits}
                  </th>
                  <th scope="col" className="num">
                    {t.plans.wavesHead.devices}
                  </th>
                  <th scope="col" className="num">
                    {t.plans.wavesHead.done}
                  </th>
                  <th scope="col" className="num">
                    {t.plans.wavesHead.late}
                  </th>
                </tr>
              </thead>
              <tbody>
                {p.waves.map((w) => (
                  <tr key={w.month ?? "none"}>
                    <th scope="row">{w.month ? month(w.month) : w.label}</th>
                    <td className="num">{count(w.visits)}</td>
                    <td className="num">{count(w.devices)}</td>
                    <td className="num">
                      <meter min={0} max={w.visits} value={w.done} aria-hidden="true" />{" "}
                      {count(w.done)}
                    </td>
                    <td className={`num${w.late > 0 ? " late" : ""}`}>{count(w.late)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
          {plan.state === "committed" && p.next.length > 0 && (
            <>
              <h2>{t.plans.next}</h2>
              <p className="meta">{t.plans.nextLead}</p>
              <ol className="visits">
                {p.next.map((v) => (
                  <li key={v.n} className="card">
                    <p className="visit-head">
                      <span className="meta">{t.plans.visit(v.n)}</span>{" "}
                      <strong>{v.month ? month(v.month) : t.plans.noMonth}</strong>
                      {v.deadline && (
                        <span className="meta"> · {t.plans.deadline(day(v.deadline))}</span>
                      )}
                    </p>
                    <p className="mono wrap">
                      {v.key.startsWith("building:") ? (
                        t.plans.building(v.key.slice(9))
                      ) : (
                        <Link to="/platz/$key" params={{ key: v.key }} search={(s) => s}>
                          {v.key}
                        </Link>
                      )}
                    </p>
                    <ul className="visit-devices">
                      {v.devices.map((d) => (
                        <li key={d.device}>
                          <Link
                            to="/geraet/$key"
                            params={{ key: d.device }}
                            search={(s) => s}
                            className="mono"
                          >
                            {d.number}
                          </Link>
                          {d.deadline && <span className="meta"> · {day(d.deadline)}</span>}
                          {d.done && (
                            <span className="badge tone-good">✓ {t.plans.deviceDone}</span>
                          )}
                        </li>
                      ))}
                    </ul>
                  </li>
                ))}
              </ol>
            </>
          )}
        </>
      )}
      {plan.state !== "draft" && <PlanWork plan={plan.id} />}
      {plan.state === "committed" && <Withdraw plan={plan} />}
    </>
  );
}

/** Open visits at each month's end: as planned (dashed) and as the register says (solid). */
function Burndown(props: { points: Schemas["BurndownPoint"][]; total: number }) {
  const pts = props.points;
  if (pts.length < 2 || props.total === 0) return null;
  const w = 600;
  const h = 160;
  const x = (i: number) => (i / (pts.length - 1)) * w;
  const y = (n: number) => h - (n / props.total) * h;
  const planned = pts.map((p, i) => `${x(i)},${y(p.planned)}`).join(" ");
  const open = pts
    .map((p, i) => (p.open == null ? null : `${x(i)},${y(p.open)}`))
    .filter(Boolean)
    .join(" ");
  const label = pts
    .map((p) =>
      t.plans.burndownPoint(
        month(p.month),
        count(p.planned),
        p.open == null ? undefined : count(p.open),
      ),
    )
    .join("; ");
  return (
    <figure className="burndown">
      <h2>{t.plans.burndown}</h2>
      <svg
        viewBox={`-4 -4 ${w + 8} ${h + 8}`}
        role="img"
        aria-label={label}
        preserveAspectRatio="none"
      >
        <polyline className="planned" points={planned} />
        {open && <polyline className="open" points={open} />}
      </svg>
      <p className="burndown-axis meta" aria-hidden="true">
        <span>{month(pts[0]?.month)}</span>
        <span>{month(pts[pts.length - 1]?.month)}</span>
      </p>
      <figcaption className="meta">{t.plans.burndownLead}</figcaption>
    </figure>
  );
}

function Withdraw({ plan }: { plan: PlanAnswer }) {
  const [by, setBy] = useState(() => (localStorage.getItem(HANDLE) ?? "").slice(0, 16));
  const [why, setWhy] = useState("");
  const withdraw = useMutation({
    mutationFn: () =>
      read(
        api.POST("/api/v1/plans/{id}/withdraw", {
          params: { path: { id: plan.id } },
          body: { by, why },
        }),
      ),
    onSuccess: (p) => {
      queries.invalidateQueries();
      queries.setQueryData(["plan", plan.number ?? plan.id], p);
    },
  });
  return (
    <Disclosure className="react-aria-Disclosure help withdraw">
      <Heading>
        <Button slot="trigger">{t.plans.withdraw}</Button>
      </Heading>
      <DisclosurePanel>
        <p>{t.plans.withdrawLead}</p>
        <Form
          className="commit-form"
          onSubmit={(e) => {
            e.preventDefault();
            withdraw.mutate();
          }}
        >
          <TextField className="field" value={by} onChange={setBy} isRequired maxLength={16}>
            <Label>{t.plans.sign}</Label>
            <Input />
          </TextField>
          <TextField
            className="field grow"
            value={why}
            onChange={setWhy}
            isRequired
            maxLength={500}
          >
            <Label>{t.plans.why}</Label>
            <Input />
            <Text slot="description" className="meta">
              {t.plans.whyHint}
            </Text>
          </TextField>
          <Button
            type="submit"
            className="button"
            isDisabled={withdraw.isPending || by.trim() === "" || why.trim() === ""}
          >
            {withdraw.isPending ? t.plans.withdrawing : t.plans.withdraw}
          </Button>
        </Form>
        {withdraw.error && (
          <p className="notice tone-bad boxed" role="alert">
            {withdraw.error.message}
          </p>
        )}
      </DisclosurePanel>
    </Disclosure>
  );
}
