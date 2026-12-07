// The Abgleich: an ERP export read through a profile, previewed against the register,
// then committed as one change set. The preview writes nothing; the server decides every
// class, refusal and Frist, the page shows them and sends the file back to commit.

import { useMutation, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import {
  Button,
  Disclosure,
  DisclosurePanel,
  DropZone,
  FileTrigger,
  Form,
  Heading,
  Input,
  Label,
  Radio,
  RadioGroup,
  Text,
  TextField,
} from "react-aria-components";
import { api, Problem, read, type Schemas } from "../api/client.ts";
import { queries } from "../app/query.ts";
import { AiNote, AiRefusal, useModel } from "../design/AiNote.tsx";
import { Head, Pending, ScrollRegion } from "../design/parts.tsx";
import { count, day, instant, size } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Report = Schemas["Report"];
const HANDLE = "nameplate.handle";

/** The file as the body: `text/csv`, the bytes as they are. */
function send(path: "/api/v1/imports/preview" | "/api/v1/imports", file: File, query: object) {
  return read<Report>(
    api.POST(path, {
      params: { query },
      body: file as unknown as string,
      bodySerializer: (b: unknown) => b as BodyInit,
      headers: { "Content-Type": "text/csv" },
    }),
  );
}

export function ImportView() {
  const profiles = useQuery({
    queryKey: ["profiles"],
    queryFn: () => read(api.GET("/api/v1/profiles")),
    staleTime: Number.POSITIVE_INFINITY,
  });
  const [profile, setProfile] = useState("standard");
  const [file, setFile] = useState<File | null>(null);
  const [handle, setHandle] = useState(() => localStorage.getItem(HANDLE) ?? "");

  const preview = useMutation({
    mutationFn: (v: { file: File; profile: string }) =>
      send("/api/v1/imports/preview", v.file, { profile: v.profile }),
  });
  const commit = useMutation({
    mutationFn: (v: { file: File; profile: string; basis: string; by: string }) =>
      send("/api/v1/imports", v.file, { profile: v.profile, basis: v.basis, by: v.by }),
    onSuccess: () => queries.invalidateQueries(),
  });

  const look = (f: File | null, p: string) => {
    commit.reset();
    if (f) preview.mutate({ file: f, profile: p });
    else preview.reset();
  };
  const choose = (files: FileList | File[] | null) => {
    const f = files?.[0] ?? null;
    setFile(f);
    look(f, profile);
  };

  if (!profiles.data) return <Pending error={profiles.error} retry={() => profiles.refetch()} />;
  const chosen = profiles.data.profiles.find((p) => p.name === profile);
  const report = commit.data ?? preview.data;
  const conflict = commit.error instanceof Problem && commit.error.code === "register-changed";

  return (
    <>
      <Head title={t.import.title} lead={t.import.lead} />
      <section className="import-setup" aria-label={t.import.profile}>
        <RadioGroup
          className="profiles"
          value={profile}
          onChange={(p) => {
            setProfile(p);
            look(file, p);
          }}
        >
          <Label className="field-label">{t.import.profile}</Label>
          {profiles.data.profiles.map((p) => (
            <Radio key={p.name} value={p.name} className="profile">
              {({ isSelected }) => (
                <>
                  <span className="profile-title">
                    <span className="profile-mark" aria-hidden="true">
                      {isSelected ? "●" : "○"}
                    </span>
                    {p.title}
                  </span>
                  <span className="meta">
                    <span className="mono">{p.name}</span> ·{" "}
                    {t.import.profileHint(p.encoding, p.delimiter)}
                  </span>
                </>
              )}
            </Radio>
          ))}
        </RadioGroup>
        {chosen && <Columns profile={chosen} />}
        <DropZone
          className="drop"
          getDropOperation={(types) =>
            types.has("text/csv") ||
            types.has("text/plain") ||
            types.has("application/vnd.ms-excel")
              ? "copy"
              : "cancel"
          }
          onDrop={async (e) => {
            const items = e.items.filter((i) => i.kind === "file");
            const files = await Promise.all(items.map((i) => i.getFile()));
            choose(files);
          }}
        >
          {file ? (
            <p className="drop-file">
              <span className="icon" aria-hidden="true">
                ▤
              </span>
              <span className="mono">{t.import.file(file.name, size(file.size))}</span>
            </p>
          ) : (
            <Text slot="label" className="drop-title">
              {t.import.drop}
            </Text>
          )}
          <span className="meta">{file ? "" : t.import.or}</span>
          <FileTrigger acceptedFileTypes={[".csv", ".txt", "text/csv"]} onSelect={choose}>
            <Button className="button">{file ? t.import.again : t.import.choose}</Button>
          </FileTrigger>
        </DropZone>
      </section>
      {preview.isPending && (
        <div className="skeleton" role="status" aria-label={t.import.reading}>
          <span className="sr">{t.import.reading}</span>
        </div>
      )}
      {preview.error && <Pending error={preview.error} retry={() => look(file, profile)} />}
      {/* A profile proposal where it helps: refused rows, or a file the profile cannot read. */}
      {file &&
        !preview.isPending &&
        ((report && !report.import && report.counts.refused > 0) ||
          (preview.error instanceof Problem && preview.error.status === 422)) && (
          <ProposeProfile file={file} profile={profile} />
        )}
      {report && !preview.isPending && (
        <Preview report={report}>
          {report.import ? (
            <Done committed={report.import} />
          ) : (
            <Form
              className="commit"
              onSubmit={(e) => {
                e.preventDefault();
                if (!file) return;
                localStorage.setItem(HANDLE, handle.trim());
                commit.mutate({ file, profile, basis: report.basis, by: handle.trim() });
              }}
            >
              {conflict ? (
                <div className="notice boxed tone-warn" role="alert">
                  <span className="icon" aria-hidden="true">
                    !
                  </span>
                  <p>{t.import.changed}</p>
                  <Button className="button" onPress={() => look(file, profile)}>
                    {t.import.reload}
                  </Button>
                </div>
              ) : (
                commit.error && <Pending error={commit.error} retry={() => commit.reset()} />
              )}
              {report.counts.facts === 0 ? (
                <p className="insight">{t.import.nothing}</p>
              ) : (
                <>
                  <TextField
                    className="field"
                    value={handle}
                    onChange={setHandle}
                    isRequired
                    maxLength={64}
                    autoComplete="nickname"
                  >
                    <Label>{t.import.handle}</Label>
                    <Input />
                    <Text slot="description" className="meta">
                      {t.import.handleHint}
                    </Text>
                  </TextField>
                  <Button
                    type="submit"
                    className="button"
                    isDisabled={commit.isPending || conflict || handle.trim() === ""}
                  >
                    {commit.isPending ? t.import.committing : t.import.commit}
                  </Button>
                  <p className="meta">{t.import.facts(count(report.counts.facts))}</p>
                </>
              )}
            </Form>
          )}
        </Preview>
      )}
    </>
  );
}

/** Abgleich mit KI: a profile proposed for this file, judged over the whole file. */
function ProposeProfile(props: { file: File; profile: string }) {
  const model = useModel();
  const propose = useMutation({
    mutationFn: () =>
      read(
        api.POST("/api/v1/proposals/profile", {
          params: { query: { profile: props.profile } },
          body: props.file as unknown as string,
          bodySerializer: (b: unknown) => b as BodyInit,
          headers: { "Content-Type": "text/csv" },
        }),
      ),
  });
  // Another file or profile: the last proposal is not this one's.
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset on input change only
  useEffect(() => propose.reset(), [props.file, props.profile]);
  const p = propose.data;
  const href = useMemo(
    () => (p ? URL.createObjectURL(new Blob([p.toml], { type: "application/toml" })) : undefined),
    [p],
  );
  useEffect(() => () => (href ? URL.revokeObjectURL(href) : undefined), [href]);
  if (!model.can("profile")) return null;
  const j = p?.judgement;
  return (
    <div className="ai-propose">
      {!p && (
        <p className="ai-propose-ask">
          <Button
            className="button ai"
            isDisabled={propose.isPending}
            onPress={() => propose.mutate()}
          >
            ✦ {propose.isPending ? t.ai.profileBusy : t.ai.profile}
          </Button>
          <span className="meta"> {t.ai.profileLead}</span>
        </p>
      )}
      <AiRefusal error={propose.error} />
      {p && j && (
        <AiNote generated={p.generated} title={t.ai.profile}>
          <p>
            <strong>{t.ai.verdict[j.verdict] ?? j.verdict}.</strong>{" "}
            {j.invalid ??
              t.ai.refusedChange(count(j.refused_before), count(j.refused_after), count(j.rows))}
          </p>
          {j.worse_count > 0 && (
            <>
              <p>{t.ai.worseLines(count(j.worse_count))}</p>
              <ul className="ai-list">
                {j.worse.map((w) => (
                  <li key={w.line}>{t.ai.worseLine(w.line, w.what)}</li>
                ))}
              </ul>
            </>
          )}
          {p.explanations.length > 0 && (
            <>
              <p>{t.ai.explanations}</p>
              <ul className="ai-list">
                {p.explanations.map((e) => (
                  <li key={`${e.column}|${e.value}`}>
                    <span className="mono">
                      {e.column} = {e.value}
                    </span>
                    : {e.text}
                  </li>
                ))}
              </ul>
            </>
          )}
          <ScrollRegion label={t.ai.toml}>
            <pre className="ai-toml">{p.toml}</pre>
          </ScrollRegion>
          <p>
            <a
              className="button"
              download={`${props.file.name.replace(/\.[^.]*$/, "")}.toml`}
              href={href}
            >
              {t.ai.download}
            </a>{" "}
            <span className="meta">{t.ai.downloadHint}</span>
          </p>
        </AiNote>
      )}
    </div>
  );
}

function Columns({ profile }: { profile: Schemas["ProfileInfo"] }) {
  return (
    <Disclosure className="react-aria-Disclosure columns">
      <Heading level={2} className="columns-head">
        <Button slot="trigger">{t.import.columns(profile.title)}</Button>
      </Heading>
      <DisclosurePanel>
        <ScrollRegion label={t.import.columnsTable}>
          <table className="list">
            <thead>
              <tr>
                <th scope="col">{t.import.columnsHead.field}</th>
                <th scope="col">{t.import.columnsHead.column}</th>
                <th scope="col">{t.import.columnsHead.codes}</th>
              </tr>
            </thead>
            <tbody>
              {profile.fields.map((f) => (
                <tr key={f.field}>
                  <td>
                    {f.label}
                    {f.required && <span className="meta"> · {t.import.required}</span>}
                  </td>
                  <td className="mono">{f.column ?? (f.value ? t.import.fixed(f.value) : "")}</td>
                  <td className="mono">{f.codes ?? ""}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollRegion>
        <p className="meta">{t.import.unmapped}</p>
      </DisclosurePanel>
    </Disclosure>
  );
}

const TILES: [keyof Schemas["Counts"] & keyof typeof t.import.counts, string, string][] = [
  ["new", "info", "+"],
  ["changed", "warn", "≠"],
  ["moved", "warn", "⇄"],
  ["removed", "warn", "−"],
  ["unchanged", "muted", "="],
  ["refused", "bad", "✕"],
];

function Preview({ report, children }: { report: Report; children: ReactNode }) {
  const c = report.counts;
  const shown = c.changed + c.moved + c.removed;
  return (
    <section className="preview" aria-live="polite">
      <p className="lead">{t.import.rows(count(c.rows))}</p>
      <ul className="tiles">
        {TILES.map(([k, tone, icon]) => (
          <li key={k} className={`tile tone-${c[k] === 0 ? "muted" : tone}`}>
            <div>
              <span className="tile-n">{count(c[k])}</span>
              <span className="tile-l">
                <span className="icon" aria-hidden="true">
                  {icon}
                </span>
                {t.import.counts[k]}
              </span>
            </div>
          </li>
        ))}
      </ul>
      {report.previously && (
        <div className="notice boxed tone-info" role="status">
          <span className="icon" aria-hidden="true">
            ◷
          </span>
          <p>{t.import.previously(instant(report.previously.at), report.previously.by)}</p>
        </div>
      )}
      {c.absent > 0 && <p className="insight">{t.import.absent(count(c.absent))}</p>}

      {children}

      {report.refusals.length > 0 && (
        <>
          <h2>{t.import.refusals}</h2>
          <p className="meta">{t.import.refusalsLead}</p>
          <ScrollRegion label={t.import.refusalsTable}>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col" className="num">
                    {t.import.refusalsHead.count}
                  </th>
                  <th scope="col">{t.import.refusalsHead.reason}</th>
                  <th scope="col">{t.import.refusalsHead.where}</th>
                  <th scope="col">{t.import.refusalsHead.lines}</th>
                </tr>
              </thead>
              <tbody>
                {report.refusals.map((g) => (
                  <tr key={`${g.code}\u0000${g.column}\u0000${g.value}`}>
                    <td className="num">{count(g.count)}</td>
                    <td>
                      {g.message}
                      <span className="meta mono"> · {g.code}</span>
                    </td>
                    <td>
                      <span className="mono">{g.column}</span>
                      {g.value && <span className="mono wrap"> „{g.value}“</span>}
                    </td>
                    <td className="mono">
                      {g.lines.join(", ")}
                      {g.count > g.lines.length && ` ${t.import.more}`}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
        </>
      )}

      {report.bauarten.length > 0 && (
        <>
          <h2>{t.import.bauarten}</h2>
          <ul className="bauarten">
            {report.bauarten.map((b) => (
              <li key={`${b.flag}:${b.designation}:${b.approval ?? ""}`}>
                <strong>
                  {b.flag} {b.designation}
                </strong>{" "}
                {b.row && <span className="meta">· {t.import.row(b.row)} · </span>}
                {b.class === "new" ? (
                  <span className="badge tone-info">{t.import.bauartNew}</span>
                ) : (
                  <span className="badge tone-warn">
                    {t.import.bauartDiffers(b.register_row ?? t.import.empty)}
                  </span>
                )}
              </li>
            ))}
          </ul>
        </>
      )}

      {report.changes.length > 0 && (
        <>
          <h2>{t.import.changes}</h2>
          <ScrollRegion label={t.import.changesTable}>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col" className="num">
                    {t.import.changesHead.line}
                  </th>
                  <th scope="col">{t.import.changesHead.device}</th>
                  <th scope="col">{t.import.changesHead.what}</th>
                  <th scope="col">{t.import.changesHead.change}</th>
                </tr>
              </thead>
              <tbody>
                {report.changes.map((ch) => (
                  <tr key={ch.line}>
                    <td className="num">{ch.line}</td>
                    <td>
                      <Link to="/geraet/$key" params={{ key: ch.device }} className="mono">
                        {ch.number}
                      </Link>
                    </td>
                    <td>{t.import.class[ch.class] ?? ch.class}</td>
                    <td>
                      {ch.fields.map((f) => (
                        <span key={f.field} className="change">
                          {f.label}: <span className="mono">{value(f.before)}</span> →{" "}
                          <span className="mono">{value(f.after)}</span>
                        </span>
                      ))}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
          {shown > report.changes.length && (
            <p className="meta">{t.import.changesMore(count(shown - report.changes.length))}</p>
          )}
        </>
      )}

      {report.fristen.compared > 0 && (
        <>
          <h2>{t.import.fristen}</h2>
          <p className="meta">
            {report.fristen.differing === 0
              ? t.import.fristenAgree(count(report.fristen.compared))
              : t.import.fristenLead(
                  count(report.fristen.differing),
                  count(report.fristen.compared),
                )}
          </p>
          {report.fristen.rows.length > 0 && (
            <ScrollRegion label={t.import.fristenTable}>
              <table className="list">
                <thead>
                  <tr>
                    <th scope="col" className="num">
                      {t.import.fristenHead.line}
                    </th>
                    <th scope="col">{t.import.fristenHead.device}</th>
                    <th scope="col" className="num">
                      {t.import.fristenHead.erp}
                    </th>
                    <th scope="col" className="num">
                      {t.import.fristenHead.nameplate}
                    </th>
                    <th scope="col">{t.import.fristenHead.why}</th>
                  </tr>
                </thead>
                <tbody>
                  {report.fristen.rows.map((f) => (
                    <tr key={f.line}>
                      <td className="num">{f.line}</td>
                      <td className="mono">{f.number}</td>
                      <td className="num">{day(f.erp)}</td>
                      <td className="num">{f.nameplate ? day(f.nameplate) : t.import.empty}</td>
                      <td className="meta">{f.rule ?? ""}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </ScrollRegion>
          )}
        </>
      )}
    </section>
  );
}

/** A value before or after: a day as a German day, else as it is. */
function value(v: string | null | undefined): string {
  return v ? day(v) : t.import.empty;
}

function Done({ committed }: { committed: Schemas["Committed"] }) {
  useEffect(() => {
    document.getElementById("committed")?.focus();
  }, []);
  return (
    <div id="committed" className="notice boxed tone-good" role="status" tabIndex={-1}>
      <span className="icon" aria-hidden="true">
        ✓
      </span>
      <p>
        {t.import.committed(count(committed.facts), committed.by)}{" "}
        <span className="meta">{t.import.committedId(committed.id)}</span>
      </p>
      <Link to="/" className="button">
        {t.import.toHorizon}
      </Link>
    </div>
  );
}
