// One device: the verdict first, then its Typenschild and where it is, why its Frist is
// what it is, what the register knew when, and its life, newest first.

import { useMutation, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { useId, useState } from "react";
import {
  Button,
  Disclosure,
  DisclosurePanel,
  FileTrigger,
  Heading,
  Input,
  Label,
  Slider,
  SliderOutput,
  SliderThumb,
  SliderTrack,
  Text,
  TextField,
} from "react-aria-components";
import { api, Problem, read, type Schemas } from "../api/client.ts";
import { queries } from "../app/query.ts";
import { AiNote, AiRefusal, useModel } from "../design/AiNote.tsx";
import { Head, Pending, SeverityBadge, toneOf } from "../design/parts.tsx";
import { day, instant, month } from "../format/format.ts";
import { t } from "../i18n/de.ts";
import { details, kindOf } from "./describe.ts";
import { Operation } from "./Gateways.tsx";

const route = getRouteApi("/geraet/$key");

type Device = Schemas["DeviceAnswer"];

export function DeviceView() {
  const { key } = route.useParams();
  const { on, known_at } = route.useSearch();
  const asked = useQuery({
    queryKey: ["device", key, on, known_at],
    queryFn: () =>
      read(
        api.GET("/api/v1/devices/{key}", { params: { path: { key }, query: { on, known_at } } }),
      ),
    retry: (n, e) => !(e instanceof Problem && e.status === 404) && n < 1,
  });
  // Everything recorded, for the scrubber's stops; the same query when not travelling.
  const now = useQuery({
    queryKey: ["device", key, on, undefined],
    queryFn: () =>
      read(api.GET("/api/v1/devices/{key}", { params: { path: { key }, query: { on } } })),
    enabled: !!known_at,
  });
  const full = known_at ? now.data : asked.data;
  const unknownThen = asked.error instanceof Problem && asked.error.code === "device-unknown-then";

  if (!asked.data && !unknownThen)
    return <Pending error={asked.error} retry={() => asked.refetch()} />;
  return (
    <>
      {asked.data ? (
        <Overview d={asked.data} />
      ) : (
        <Head kicker={t.device.kicker} title={t.device.unknown} />
      )}
      {unknownThen && (
        <p className="notice tone-info" role="status">
          <span className="icon" aria-hidden="true">
            ⏱
          </span>
          {t.device.unknownThen}
        </p>
      )}
      {full && <Scrubber history={full.history} knownAt={known_at} />}
      {asked.data && <Life d={asked.data} />}
    </>
  );
}

function Overview({ d }: { d: Device }) {
  const f = d.frist;
  const [tone, icon] = toneOf(f.status);
  const when = f.ended_early_on ?? f.last_day ?? "";
  return (
    <>
      <Head
        kicker={t.device.kicker}
        title={d.number}
        mono
        lead={t.device.by(d.bauart.designation, d.bauart.flag)}
      />
      <section className={`verdict tone-${tone}`} aria-label={t.device.period}>
        <span className="verdict-icon" aria-hidden="true">
          {icon}
        </span>
        <div>
          <p className="verdict-title">{t.device.verdict[f.status](day(when))}</p>
          {f.reason ? (
            <p>{f.reason}</p>
          ) : (
            f.period &&
            f.row && (
              <p>
                {t.device.basis(
                  f.period,
                  f.row,
                  f.usable_through && f.usable_through !== f.last_day
                    ? day(f.usable_through)
                    : undefined,
                )}
              </p>
            )
          )}
        </div>
      </section>
      {f.status === "no-frist" && !f.row && <ProposeRow d={d} />}
      {d.findings.length > 0 && <DeviceFindings findings={d.findings} />}
      {d.plans.length > 0 && <Planned plans={d.plans} />}
      <div className="split">
        <Plate d={d} />
        <Where d={d} />
      </div>
      {d.operation && <Operation g={d.operation} />}
      <CheckPlate d={d} />
      {f.steps.length > 0 && <Why steps={f.steps} />}
    </>
  );
}

const HANDLE = "nameplate.handle";

/** Who confirms a proposal: kept for the next time, as on the other forms. */
function useHandle() {
  const [by, setBy] = useState(() => (localStorage.getItem(HANDLE) ?? "").slice(0, 16));
  const keep = () => localStorage.setItem(HANDLE, by.trim());
  const field = (
    <TextField
      className="field"
      value={by}
      onChange={setBy}
      isRequired
      maxLength={16}
      autoComplete="nickname"
    >
      <Label>{t.ai.by}</Label>
      <Input />
      <Text slot="description" className="meta">
        {t.ai.byHint}
      </Text>
    </TextField>
  );
  return { by: by.trim(), keep, field };
}

/** A recorded confirmation: invalidate everything the correction may change. */
function useConfirm<B>(
  path: "/api/v1/proposals/bauart/confirm" | "/api/v1/proposals/plate/confirm",
) {
  return useMutation({
    mutationFn: (body: B) =>
      read(api.POST(path, { body: body as never })) as Promise<Schemas["Confirmed"]>,
    onSuccess: () => queries.invalidateQueries(),
  });
}

/** Zeile vorschlagen: a device without basis, its Bauart's row as the model sees it. */
function ProposeRow({ d }: { d: Device }) {
  const model = useModel();
  const handle = useHandle();
  const propose = useMutation({
    mutationFn: () => read(api.POST("/api/v1/proposals/bauart", { body: { bauart: d.bauart.id } })),
  });
  const confirm = useConfirm<Schemas["BauartConfirm"]>("/api/v1/proposals/bauart/confirm");
  if (!model.can("bauart")) return null;
  const p = propose.data;
  return (
    <div className="ai-propose">
      {!p && (
        <p className="ai-propose-ask">
          <Button
            className="button ai"
            isDisabled={propose.isPending}
            onPress={() => propose.mutate()}
          >
            ✦ {propose.isPending ? t.ai.bauartBusy : t.ai.bauart}
          </Button>
          <span className="meta"> {t.ai.bauartLead}</span>
        </p>
      )}
      <AiRefusal error={propose.error} />
      {p && (
        <AiNote generated={p.generated} title={t.ai.bauart}>
          <p>
            <strong>
              {p.row ? t.ai.row(p.row, p.row_name ?? "") : p.exempt ? t.ai.exempt : t.ai.question}
            </strong>
            {p.verdict && (
              <span
                className={`badge tone-${p.verdict === "fits" ? "good" : p.verdict === "unknown" ? "muted" : "bad"}`}
              >
                {" "}
                {t.ai.rowVerdict[p.verdict] ?? p.verdict}
              </span>
            )}
          </p>
          <p>{p.exempt ?? p.question ?? p.reason}</p>
          {p.verdict_text && <p className="meta">{p.verdict_text}</p>}
          {confirm.data ? (
            <p className="notice tone-good boxed" role="status">
              {t.ai.confirmed(confirm.data.source)}
            </p>
          ) : (
            (p.row || p.exempt) &&
            p.verdict !== "contradicts" &&
            p.verdict !== "not-a-row" && (
              <form
                className="commit-form"
                onSubmit={(e) => {
                  e.preventDefault();
                  handle.keep();
                  confirm.mutate({
                    bauart: d.bauart.id,
                    row: p.row ?? null,
                    exempt: p.exempt ?? null,
                    by: handle.by,
                  });
                }}
              >
                {handle.field}
                <Button
                  type="submit"
                  className="button"
                  isDisabled={confirm.isPending || handle.by === ""}
                >
                  {p.row ? t.ai.takeRow(p.row) : t.ai.takeExempt}
                </Button>
              </form>
            )
          )}
          <AiRefusal error={confirm.error} />
        </AiNote>
      )}
    </div>
  );
}

/** Typenschild prüfen: a photo read by the model, compared field by field with the register. */
function CheckPlate({ d }: { d: Device }) {
  const model = useModel();
  const handle = useHandle();
  const read_ = useMutation({
    mutationFn: (file: File) =>
      read(
        api.POST("/api/v1/proposals/plate", {
          params: { query: { device: d.id } },
          body: file as unknown as number[],
          bodySerializer: (b: unknown) => b as BodyInit,
          headers: { "Content-Type": file.type || "image/jpeg" },
        }),
      ),
  });
  const confirm = useConfirm<Schemas["PlateConfirm"]>("/api/v1/proposals/plate/confirm");
  if (!model.can("plate")) return null;
  const p = read_.data;
  const differs = (field: string) =>
    p?.fields.find((f) => f.field === field && f.check === "differs" && f.read)?.read ?? null;
  const marking = differs("marking");
  const serial = differs("serial");
  return (
    <div className="ai-propose">
      <p className="ai-propose-ask">
        <FileTrigger
          acceptedFileTypes={["image/jpeg", "image/png", "image/webp"]}
          onSelect={(files) => {
            const f = files?.[0];
            if (f) {
              confirm.reset();
              read_.mutate(f);
            }
          }}
        >
          <Button className="button ai" isDisabled={read_.isPending}>
            ✦ {read_.isPending ? t.ai.plateBusy : t.ai.plate}
          </Button>
        </FileTrigger>
        <span className="meta"> {t.ai.plateLead}</span>
      </p>
      <AiRefusal error={read_.error} />
      {p && (
        <AiNote generated={p.generated} title={t.ai.plate}>
          <table className="ai-compare">
            <thead>
              <tr>
                <th scope="col">{t.ai.field}</th>
                <th scope="col">{t.ai.read}</th>
                <th scope="col">{t.ai.recorded}</th>
                <th scope="col">{t.ai.compared}</th>
              </tr>
            </thead>
            <tbody>
              {p.fields.map((f) => (
                <tr key={f.field} className={f.check}>
                  <th scope="row">{f.label}</th>
                  <td className="mono">{f.read ?? "–"}</td>
                  <td className="mono">{f.recorded ?? "–"}</td>
                  <td>
                    {t.ai.check[f.check] ?? f.check}
                    {f.note && <span className="meta"> · {f.note}</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {p.fristende && (
            <p>
              <strong>
                {t.ai.fristende(
                  p.fristende.register ? day(p.fristende.register) : "–",
                  p.fristende.plate ? day(p.fristende.plate) : "–",
                )}
              </strong>
            </p>
          )}
          {confirm.data ? (
            <p className="notice tone-good boxed" role="status">
              {t.ai.confirmed(confirm.data.source)}
            </p>
          ) : (
            (marking || serial) && (
              <form
                className="commit-form"
                onSubmit={(e) => {
                  e.preventDefault();
                  handle.keep();
                  confirm.mutate({ device: d.id, marking, serial, by: handle.by });
                }}
              >
                {handle.field}
                <Button
                  type="submit"
                  className="button"
                  isDisabled={confirm.isPending || handle.by === ""}
                >
                  {[marking && t.ai.takeMarking(marking), serial && t.ai.takeSerial(serial)]
                    .filter(Boolean)
                    .join(" · ")}
                </Button>
              </form>
            )
          )}
          <AiRefusal error={confirm.error} />
        </AiNote>
      )}
    </div>
  );
}

/** The committed plans this device is a member of, with its visit. */
function Planned({ plans }: { plans: Schemas["DevicePlanVisit"][] }) {
  return (
    <section className="card" aria-labelledby="planned">
      <h2 id="planned">{t.plans.deviceTitle}</h2>
      <ul className="plain">
        {plans.map((p) => (
          <li key={p.id}>
            <Link to="/plaene/$id" params={{ id: p.plan }}>
              {t.plans.deviceVisit(p.plan, p.month ? month(p.month) : t.plans.noMonth)}
            </Link>
            <span className="meta"> · {p.title}</span>
            {p.done && <span className="badge tone-good"> ✓ {t.plans.deviceDone}</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** What the checks find on this device on the Stichtag, gravest first, each with its rule. */
function DeviceFindings({ findings }: { findings: Schemas["DeviceFinding"][] }) {
  return (
    <section className="card findings" aria-labelledby="findings">
      <h2 id="findings">{t.findings.device}</h2>
      <ul>
        {findings.map((f) => (
          <li key={f.code}>
            <div className="check-head">
              <SeverityBadge severity={f.severity} />
              <span className="finding-title">{f.title}</span>
              {f.since && <span className="meta">{t.findings.since(day(f.since))}</span>}
            </div>
            <p className="check-action">
              <strong>{t.findings.next}:</strong> {f.action}
            </p>
            <Disclosure className="react-aria-Disclosure rule">
              <Heading>
                <Button slot="trigger">
                  {t.findings.rule}: {f.rule.reference}
                </Button>
              </Heading>
              <DisclosurePanel>
                <blockquote lang="de">{f.rule.wording}</blockquote>
              </DisclosurePanel>
            </Disclosure>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The Typenschild: what is stamped on the device, on brass. */
function Plate({ d }: { d: Device }) {
  return (
    <figure className="plate" aria-label={t.device.plate}>
      {["tl", "tr", "bl", "br"].map((c) => (
        <span key={c} className={`screw ${c}`} aria-hidden="true" />
      ))}
      <p className="plate-kicker">
        {d.bauart.flag} · {d.bauart.designation}
      </p>
      <dl>
        <dt>{t.device.serial}</dt>
        <dd className="mono">{d.serial}</dd>
        {d.din && (
          <>
            <dt>{t.device.din}</dt>
            <dd className="mono">{d.din}</dd>
          </>
        )}
        {d.marking && (
          <>
            <dt>{t.device.marking}</dt>
            <dd>
              <span className="stamp">{d.marking}</span>
            </dd>
          </>
        )}
        {d.frist.row && (
          <>
            <dt>{t.device.anlage7}</dt>
            <dd>{t.horizon.row(d.frist.row)}</dd>
          </>
        )}
        {d.frist.period && (
          <>
            <dt>{t.device.period}</dt>
            <dd>{d.frist.period}</dd>
          </>
        )}
      </dl>
      {d.external_ids.length > 0 && <p className="plate-ids mono">{d.external_ids.join(" · ")}</p>}
    </figure>
  );
}

function Where({ d }: { d: Device }) {
  const f = d.frist;
  return (
    <section className="card" aria-labelledby="where">
      <h2 id="where">{t.device.where(day(d.as_of.on))}</h2>
      {d.installed ? (
        <p className="where-state">
          <Link to="/platz/$key" params={{ key: d.installed.place }} className="mono">
            {d.installed.place}
          </Link>{" "}
          <span className="meta">
            · {t.role[d.installed.role] ?? d.installed.role} ·{" "}
            {t.device.since(day(d.installed.since))}
          </span>
        </p>
      ) : (
        <p className="where-state">
          {d.lifecycle ? (t.lifecycle[d.lifecycle] ?? d.lifecycle) : t.device.notYet}
        </p>
      )}
      <dl className="facts">
        <dt>{t.device.received}</dt>
        <dd>{day(d.received)}</dd>
        {f.last_day && (
          <>
            <dt>{t.device.lastDay}</dt>
            <dd>{day(f.last_day)}</dd>
          </>
        )}
        {d.lot && (
          <>
            <dt>{t.lots.kicker}</dt>
            <dd>
              <Link to="/lose/$id" params={{ id: d.lot }} search={(s) => s}>
                {t.lots.deviceLot}
              </Link>
            </dd>
          </>
        )}
        {f.usable_through && (
          <>
            <dt>{t.device.usableThrough}</dt>
            <dd>{day(f.usable_through)}</dd>
          </>
        )}
        {d.retired && (
          <>
            <dt>{t.device.retired}</dt>
            <dd>{day(d.retired)}</dd>
          </>
        )}
        {d.disposed && (
          <>
            <dt>{t.device.disposed}</dt>
            <dd>{day(d.disposed)}</dd>
          </>
        )}
      </dl>
      {d.cache_matches != null && (
        <p className={`cache tone-${d.cache_matches ? "good" : "warn"}`}>
          <span className="icon" aria-hidden="true">
            {d.cache_matches ? "✓" : "!"}
          </span>{" "}
          {d.cache_matches ? t.device.cacheOk : t.device.cacheOff}
        </p>
      )}
    </section>
  );
}

/** The Herleitung, step by step, each with its paragraph and wording. */
export function Why({ steps, title }: { steps: Schemas["StepAnswer"][]; title?: string }) {
  return (
    <section aria-labelledby="why">
      <h2 id="why">{title ?? t.device.why}</h2>
      <ol className="steps">
        {steps.map((s, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: steps are an ordered derivation, never reordered
          <li key={i}>
            <div className="step-head">
              <span>{s.text}</span>
              <span className="step-result">→ {s.result}</span>
              {s.inference && (
                <span className="badge tone-info" title={t.device.inferenceHint}>
                  {t.device.inference}
                </span>
              )}
            </div>
            <Disclosure>
              <Heading>
                <Button slot="trigger">{s.rule}</Button>
              </Heading>
              <DisclosurePanel>
                <blockquote lang="de">{s.quote}</blockquote>
              </DisclosurePanel>
            </Disclosure>
          </li>
        ))}
      </ol>
    </section>
  );
}

/** The Kenntnisstand scrubber: one stop per recording, the last one „jetzt". */
function Scrubber({
  history,
  knownAt,
}: {
  history: Schemas["HistoryEntry"][];
  knownAt: string | undefined;
}) {
  const navigate = route.useNavigate();
  const stops = [
    ...new Set(
      history.flatMap((h) => [h.recorded_at, ...(h.correction ? [h.correction.recorded_at] : [])]),
    ),
  ].sort();
  const at = (i: number) => (i >= stops.length ? undefined : stops[i]);
  const current = knownAt
    ? Math.max(0, stops.filter((s) => s <= knownAt).length - 1)
    : stops.length;
  const [value, setValue] = useState<number | null>(null);
  const output = useId();
  const shown = value ?? current;
  if (stops.length < 2) return null;
  const label = (i: number) => (at(i) ? t.device.scrubValue(instant(at(i))) : t.time.now);
  return (
    <section className="scrub" aria-labelledby="scrub">
      <h2 id="scrub">{t.device.scrub}</h2>
      <p className="meta">{t.device.scrubLead}</p>
      <Slider
        minValue={0}
        maxValue={stops.length}
        value={shown}
        onChange={(v) => setValue(v as number)}
        onChangeEnd={(v) => {
          setValue(null);
          navigate({ search: (p) => ({ ...p, known_at: at(v as number) }) });
        }}
      >
        <Label className="sr">{t.time.knownAt}</Label>
        <SliderOutput>
          {({ state }) => <span id={output}>{label(state.values[0] ?? shown)}</span>}
        </SliderOutput>
        <SliderTrack>
          {({ state }) => (
            <>
              <div className="track-fill" style={{ width: `${state.getThumbPercent(0) * 100}%` }} />
              {[...stops.keys(), stops.length].map((i) => (
                <span
                  key={i}
                  className="tick"
                  style={{ left: `${(i / stops.length) * 100}%` }}
                  aria-hidden="true"
                />
              ))}
              <SliderThumb aria-describedby={output} />
            </>
          )}
        </SliderTrack>
      </Slider>
    </section>
  );
}

/** What happened, newest first; a correction strikes the original and stays beside it. */
function Life({ d }: { d: Device }) {
  const entries = [...d.history].reverse();
  return (
    <section aria-labelledby="life">
      <h2 id="life">{t.device.life}</h2>
      <p className="meta">{t.device.lifeLead}</p>
      <ol className="timeline">
        {entries.map((h) => {
          const c = h.correction;
          const original = (
            <>
              <strong>{kindOf(h.content, h.kind)}</strong>
              {details(h.content).map((l) => ` · ${l}`)}
            </>
          );
          return (
            <li key={h.fact} className={c ? "corrected" : undefined}>
              <span className="when">{day(h.effective)}</span>
              <div className="what">
                {c ? <del>{original}</del> : original}
                {c?.replacement && (
                  <ins>
                    {kindOf(c.replacement, h.kind)}
                    {details(c.replacement).map((l) => ` · ${l}`)}
                  </ins>
                )}
                <span className="meta">
                  {t.device.recorded(instant(h.recorded_at), h.source)}
                  <TravelTo when={h.recorded_at} />
                </span>
                {c && (
                  <span className="meta">
                    {(c.replacement ? t.device.corrected : t.device.retracted)(
                      instant(c.recorded_at),
                      c.source,
                    )}
                    <TravelTo when={c.recorded_at} />
                  </span>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

/** „So war es damals": the page as it was known right after this recording. */
function TravelTo({ when }: { when: string }) {
  return (
    <Link from="/geraet/$key" to="." search={(p) => ({ ...p, known_at: when })}>
      {t.device.travelTo}
    </Link>
  );
}
