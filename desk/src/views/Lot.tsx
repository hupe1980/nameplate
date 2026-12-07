// One lot as a countdown: the latest safe day to begin the tests leads, then the best
// window and what each start year buys, the sample, what was checked for homogeneity, the
// Losakte and the Bescheid, entered once for every member. The Herleitung quotes every rule.

import { useMutation, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link, useSearch } from "@tanstack/react-router";
import { useState } from "react";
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
  TextField,
} from "react-aria-components";
import { api, read, type Schemas } from "../api/client.ts";
import { queries } from "../app/query.ts";
import { Head, Pending } from "../design/parts.tsx";
import { count, day } from "../format/format.ts";
import { t } from "../i18n/de.ts";
import { Why } from "./Device.tsx";
import { Countdown, SetupFields, useSetup, Verdict } from "./Lots.tsx";

const route = getRouteApi("/lose/$id");
const HANDLE = "nameplate.handle";

/** The parts of the Stichprobe's answer the page shows (`stichprobe` of `nameplate.rule/1`). */
interface Assessment {
  window_opens: string;
  replacement_days: number;
  replacement_starts?: string | null;
  extension_years: number;
  by_start_year: { year: number; extended_to: string }[];
  plan?: {
    kind: string;
    row: number;
    stages: { n: number; ac: number; re?: number | null }[];
  } | null;
}

interface Derivation {
  steps: Schemas["StepAnswer"][];
}

export function LotView() {
  const { id } = route.useParams();
  const { on } = useSearch({ strict: false });
  const [setup, change] = useSetup();
  const [category, setCategory] = useState<string | undefined>();
  const lot = useQuery({
    queryKey: ["lot", id, on, setup, category],
    queryFn: () =>
      read(
        api.GET("/api/v1/lots/{id}", {
          params: {
            path: { id },
            query: { on, land: setup?.land, capacity: setup?.capacity, category },
          },
        }),
      ),
    enabled: setup !== null,
  });
  if (setup === null) {
    return (
      <>
        <Head kicker={t.lots.kicker} title={t.lots.setup} lead={t.lots.setupLead} />
        <SetupFields setup={setup} onChange={change} />
      </>
    );
  }
  if (!lot.data) return <Pending error={lot.error} retry={() => lot.refetch()} />;
  return (
    <Lot
      answer={lot.data}
      on={on}
      category={category}
      setCategory={setCategory}
      setup={<SetupFields setup={setup} onChange={change} />}
    />
  );
}

function Lot(props: {
  answer: Schemas["LotAnswer"];
  on: string | undefined;
  category: string | undefined;
  setCategory: (c: string) => void;
  setup: React.ReactNode;
}) {
  const { lot: l, homogeneity: h } = props.answer;
  const a = props.answer.assessment as Assessment | null | undefined;
  const steps = (props.answer.derivation as Derivation | null | undefined)?.steps ?? [];
  const best = l.best;
  const stage = a?.plan?.stages[0];
  const losakte = `/api/v1/lots/${encodeURIComponent(l.id)}/losakte.csv${props.on ? `?on=${props.on}` : ""}`;
  return (
    <>
      <Head
        kicker={`${t.lots.kicker} · ${l.kind}`}
        title={`${l.flag} ${l.designation}`}
        lead={
          <>
            {t.lots.size(count(l.size))} · {t.lots.ends(day(l.last_day))}
            {a && <> · {t.lots.window(day(a.window_opens))}</>}
          </>
        }
      />
      <section
        className={`countdown card tone-${t.lots.verdictTone[l.verdict ?? "not-sampleable"]}`}
      >
        <p className="countdown-verdict">
          <Verdict line={l} />
        </p>
        {l.safe_start && (
          <>
            <p className="countdown-label">{t.lots.safe}</p>
            <p className="countdown-day">
              <Countdown line={l} />
            </p>
            {a && (
              <p className="meta">
                {t.lots.safeWhy(
                  count(a.replacement_days),
                  day(a.replacement_starts ?? ""),
                  // GM-VA SPV 7.2: six months for electricity, 28 calendar days otherwise.
                  l.row.startsWith("6.") ? "6 Monate" : "28 Kalendertage",
                )}
              </p>
            )}
          </>
        )}
        {best && (
          <p className="countdown-best">
            <strong>{t.lots.best}:</strong> {day(best.from)}–{day(best.to)}{" "}
            {t.lots.to(day(best.extended_to))}
          </p>
        )}
        <p className="decision">{props.answer.decision}</p>
      </section>

      <div className="lot-actions">
        <a className="button" href={losakte} download>
          {t.lots.losakte}
        </a>
        <Link className="button quiet" to="/geraete" search={(s) => ({ ...s, q: l.query })}>
          {t.lots.devices}
        </Link>
        <span className="meta">{t.lots.losakteHint}</span>
      </div>

      {a && a.by_start_year.length > 0 && (
        <section aria-labelledby="by-year">
          <h2 id="by-year">{t.lots.byYear}</h2>
          <ul className="by-year">
            {a.by_start_year.map((y) => (
              <li
                key={y.year}
                className={best?.from.startsWith(String(y.year)) ? "best" : undefined}
              >
                <span>{t.lots.startIn(y.year)}</span>{" "}
                <strong>{t.lots.until(day(y.extended_to))}</strong>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section aria-labelledby="sample">
        <h2 id="sample">{t.lots.plan}</h2>
        <p>
          {a?.plan && stage
            ? t.lots.planLine(a.plan.kind, a.plan.row, stage.n, stage.ac, stage.re)
            : t.lots.noPlan}
          {a && <span className="meta"> · {t.lots.extension(a.extension_years)}</span>}
        </p>
        <RadioGroup
          className="field reasons"
          value={props.category ?? l.category}
          onChange={props.setCategory}
          orientation="horizontal"
        >
          <Label>{t.lots.category}</Label>
          {["4.1", "4.2", "4.3"].map((c) => (
            <Radio key={c} value={c} className="chip-radio">
              {c}
            </Radio>
          ))}
        </RadioGroup>
        <p className="meta">{l.category_assumed ?? t.lots.categoryNamed}</p>
        {props.setup}
      </section>

      <section aria-labelledby="homogeneity">
        <h2 id="homogeneity">{t.lots.homogeneity}</h2>
        <p className="meta">{t.lots.homogeneityLead}</p>
        <ul className="checks">
          {h.checked.map((c) => (
            <li key={c.label} className={`tone-${c.ok ? "good" : "bad"}`}>
              <span className="icon" aria-hidden="true">
                {c.ok ? "✓" : "✕"}
              </span>{" "}
              <strong>{c.label}:</strong> {c.detail}
            </li>
          ))}
          <li className="tone-muted">
            <span className="icon" aria-hidden="true">
              ?
            </span>{" "}
            <strong>{t.lots.unchecked}:</strong> {h.unchecked.join(", ")}
          </li>
        </ul>
        {h.in_stock + h.ended_early > 0 && (
          <p className="meta">{t.lots.leftOut(count(h.in_stock), count(h.ended_early))}</p>
        )}
        {props.answer.prior_lots.length > 0 && (
          <p>
            <strong>{t.lots.prior}:</strong>{" "}
            <span className="mono">{props.answer.prior_lots.join(", ")}</span>
          </p>
        )}
      </section>

      <Bescheid lot={l} on={props.on} />
      {steps.length > 0 && <Why steps={steps} title={t.lots.why} />}
    </>
  );
}

function Bescheid({ lot, on }: { lot: Schemas["LotLine"]; on: string | undefined }) {
  const [by, setBy] = useState(() => (localStorage.getItem(HANDLE) ?? "").slice(0, 16));
  const thisYear = Number.parseInt(lot.last_day.slice(0, 4), 10);
  const [decided, setDecided] = useState("");
  const [testsBegan, setTestsBegan] = useState(thisYear);
  const [years, setYears] = useState(5);
  const [losnummer, setLosnummer] = useState("");
  const record = useMutation({
    mutationFn: () => {
      localStorage.setItem(HANDLE, by.trim());
      return read(
        api.POST("/api/v1/lots/{id}/bescheid", {
          params: { path: { id: lot.id } },
          body: {
            decided,
            tests_began: testsBegan,
            years,
            losnummer: losnummer.trim() || null,
            members: lot.size,
            by,
            on: on ?? null,
          },
        }),
      );
    },
    onSuccess: () => queries.invalidateQueries(),
  });
  return (
    <Disclosure className="react-aria-Disclosure help withdraw">
      <Heading>
        <Button slot="trigger">{t.lots.bescheid}</Button>
      </Heading>
      <DisclosurePanel>
        <p>{t.lots.bescheidLead}</p>
        {record.data ? (
          <p className="notice tone-good boxed" role="status">
            {t.lots.recorded(count(record.data.recorded))}
          </p>
        ) : (
          <Form
            className="commit-form"
            onSubmit={(e) => {
              e.preventDefault();
              record.mutate();
            }}
          >
            <TextField className="field" value={decided} onChange={setDecided} isRequired>
              <Label>{t.lots.decided}</Label>
              <Input type="date" />
            </TextField>
            <NumberField
              className="field"
              value={testsBegan}
              onChange={setTestsBegan}
              minValue={1900}
              maxValue={2200}
              formatOptions={{ useGrouping: false }}
              isRequired
            >
              <Label>{t.lots.testsBegan}</Label>
              <Input />
            </NumberField>
            <NumberField
              className="field"
              value={years}
              onChange={setYears}
              minValue={1}
              maxValue={20}
              isRequired
            >
              <Label>{t.lots.years}</Label>
              <Input />
            </NumberField>
            <TextField className="field" value={losnummer} onChange={setLosnummer} maxLength={64}>
              <Label>{t.lots.losnummer}</Label>
              <Input className="react-aria-Input mono" />
            </TextField>
            <TextField className="field" value={by} onChange={setBy} isRequired maxLength={16}>
              <Label>{t.lots.sign}</Label>
              <Input />
            </TextField>
            <Button
              type="submit"
              className="button"
              isDisabled={record.isPending || by.trim() === "" || decided === ""}
            >
              {record.isPending
                ? t.lots.recording
                : `${t.lots.bescheid} ${t.lots.members(count(lot.size))}`}
            </Button>
          </Form>
        )}
        {record.error && (
          <p className="notice tone-bad boxed" role="alert">
            {record.error.message}
          </p>
        )}
      </DisclosurePanel>
    </Disclosure>
  );
}
