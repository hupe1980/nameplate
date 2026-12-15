// A committed plan's Aufträge: each visit as a work-request@1 Request for the field, what
// came back, and what a person still has to look at. The server builds, sends and applies;
// the desk shows, filters by state, settles notes and applies a line again.

import { useMutation, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import {
  Button,
  Dialog,
  Form,
  Heading,
  Input,
  Label,
  Modal,
  ModalOverlay,
  Text,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
} from "react-aria-components";
import { api, read, type Schemas } from "../api/client.ts";
import { queries } from "../app/query.ts";
import { FindingMark, ScrollRegion } from "../design/parts.tsx";
import { count, day, instant } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Summary = Schemas["RequestSummary"];
type Line = Schemas["LineAnswer"];

const HANDLE = "nameplate.handle";
const ORDER = Object.keys(t.work.state);

/** A request's state: its sign and its word, never colour alone. */
export function WorkState({ state }: { state: string }) {
  const [word, sign, tone] = t.work.state[state] ?? [state, "·", "muted"];
  return (
    <span className={`badge tone-${tone}`}>
      <span className="icon" aria-hidden="true">
        {sign}
      </span>
      {word}
    </span>
  );
}

export function PlanWork({ plan }: { plan: string }) {
  const [state, setState] = useState<string>("");
  const [pages, setPages] = useState<string[]>([""]);
  const [open, setOpen] = useState<string | null>(null);
  const work = useQuery({
    queryKey: ["plan-work", plan, state, pages],
    queryFn: async () => {
      const all = await Promise.all(
        pages.map((after) =>
          read(
            api.GET("/api/v1/plans/{id}/work", {
              params: {
                path: { id: plan },
                query: { ...(state ? { state } : {}), ...(after ? { after } : {}) },
              },
            }),
          ),
        ),
      );
      const last = all[all.length - 1];
      return last && { ...last, requests: all.flatMap((p) => p.requests) };
    },
  });
  const w = work.data;
  if (!w) return null;
  const total = Object.values(w.counts).reduce((n, c) => n + c, 0);
  if (total === 0 && w.left_out === 0) return null;
  const filter = (s: string) => {
    setState(s);
    setPages([""]);
  };
  return (
    <section className="work" aria-labelledby="work-title">
      <h2 id="work-title">{t.work.title}</h2>
      <p className="meta">{t.work.lead}</p>
      {w.shadow ? (
        <div className="notice tone-warn boxed" role="note">
          <span className="icon" aria-hidden="true">
            ◑
          </span>
          <p>
            <strong>{t.work.shadow}</strong> {t.work.shadowHint}
          </p>
        </div>
      ) : (
        w.endpoint && <p className="meta">{t.work.sending(w.endpoint)}</p>
      )}
      <ToggleButtonGroup
        className="chips work-filter"
        aria-label={t.work.filter}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={[state || "all"]}
        onSelectionChange={(keys) => {
          const k = [...keys][0];
          filter(k === "all" || k === undefined ? "" : String(k));
        }}
      >
        <ToggleButton id="all" className="chip-toggle">
          {t.work.all} <span className="count">{count(total)}</span>
        </ToggleButton>
        {ORDER.filter((s) => (w.counts[s] ?? 0) > 0).map((s) => (
          <ToggleButton key={s} id={s} className="chip-toggle">
            <WorkState state={s} /> <span className="count">{count(w.counts[s] ?? 0)}</span>
          </ToggleButton>
        ))}
      </ToggleButtonGroup>
      {w.open_notes > 0 && (
        <p className="notice tone-info boxed">
          <FindingMark code="auftrag" /> {t.work.openNotes(w.open_notes, count(w.open_notes))}
        </p>
      )}
      {w.left_out > 0 && <p className="meta">{t.work.leftOut(count(w.left_out))}</p>}
      {w.requests.length === 0 ? (
        <p className="meta">{t.work.none}</p>
      ) : (
        <ScrollRegion label={t.work.caption}>
          <table className="list">
            <caption className="sr">{t.work.caption}</caption>
            <thead>
              <tr>
                <th scope="col">{t.work.head.reference}</th>
                <th scope="col">{t.work.head.window}</th>
                <th scope="col">{t.work.head.site}</th>
                <th scope="col">{t.work.head.state}</th>
                <th scope="col" className="num">
                  {t.work.head.lines}
                </th>
              </tr>
            </thead>
            <tbody>
              {w.requests.map((r) => (
                <Row key={r.reference} r={r} open={() => setOpen(r.reference)} />
              ))}
            </tbody>
          </table>
        </ScrollRegion>
      )}
      {w.next && (
        <Button
          className="button quiet"
          isDisabled={work.isFetching}
          onPress={() => setPages((p) => [...p, w.next ?? ""])}
        >
          {t.work.more}
        </Button>
      )}
      {open && <Drawer reference={open} close={() => setOpen(null)} />}
    </section>
  );
}

function Row({ r, open }: { r: Summary; open: () => void }) {
  return (
    <tr>
      <th scope="row">
        <Button className="link-button mono" onPress={open} aria-label={t.work.open(r.reference)}>
          {r.reference.replace("nameplate:plan/", "")}
        </Button>
      </th>
      <td>{r.earliest && r.due ? t.work.window(day(r.earliest), day(r.due)) : "–"}</td>
      <td className="mono wrap">{r.site}</td>
      <td>
        <WorkState state={r.state} />
        {r.open_notes > 0 && (
          <>
            {" "}
            <FindingMark code="auftrag" />
          </>
        )}
        {r.cancel_by_hand && <span className="meta"> · {t.work.cancelByHand}</span>}
        {r.attempts > 0 && r.last_error && (
          <span className="meta"> · {t.work.attempts(r.attempts, r.last_error)}</span>
        )}
      </td>
      <td className="num">
        <meter min={0} max={r.lines_total} value={r.lines_done} aria-hidden="true" />{" "}
        {count(r.lines_done)} / {count(r.lines_total)}
      </td>
    </tr>
  );
}

function Drawer({ reference, close }: { reference: string; close: () => void }) {
  const request = useQuery({
    queryKey: ["work", reference],
    queryFn: () => read(api.GET("/api/v1/work/{reference}", { params: { path: { reference } } })),
  });
  const r = request.data;
  return (
    <ModalOverlay
      isOpen
      isDismissable
      onOpenChange={(o) => !o && close()}
      className="drawer-overlay"
    >
      <Modal className="drawer">
        <Dialog aria-labelledby="drawer-title">
          <header className="drawer-head">
            <Heading slot="title" id="drawer-title" className="drawer-title mono">
              {reference.replace("nameplate:plan/", "")}
            </Heading>
            <Button className="button quiet" onPress={close}>
              {t.work.close}
            </Button>
          </header>
          {r && (
            <>
              <p className="meta">
                {r.earliest && r.due && t.work.window(day(r.earliest), day(r.due))} ·{" "}
                <span className="mono">{r.site}</span>
              </p>
              <p>
                <WorkState state={r.state} />
                {r.work_order && <span className="meta"> · {t.work.workOrder(r.work_order)}</span>}
              </p>
              {r.reason && <p className="notice tone-bad boxed">{t.work.reason(r.reason)}</p>}
              <h3>{t.work.lines}</h3>
              <ol className="work-lines">
                {r.lines.map((l) => (
                  <LineItem key={l.line} reference={reference} l={l} />
                ))}
              </ol>
              <h3>{t.work.events}</h3>
              {r.events.length === 0 ? (
                <p className="meta">{t.work.eventsNone}</p>
              ) : (
                <ul className="work-events">
                  {r.events.map((e) => (
                    <li key={`${e.source}/${e.id}`}>
                      <WorkState state={e.state} /> <span className="meta">{instant(e.at)}</span>
                    </li>
                  ))}
                </ul>
              )}
              <Json value={r.document} />
            </>
          )}
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function LineItem({ reference, l }: { reference: string; l: Line }) {
  const [by, setBy] = useState(() => (localStorage.getItem(HANDLE) ?? "").slice(0, 64));
  const refresh = () => {
    queries.invalidateQueries({ queryKey: ["work", reference] });
    queries.invalidateQueries({ queryKey: ["plan-work"] });
  };
  const settle = useMutation({
    mutationFn: () =>
      read(
        api.POST("/api/v1/work/{reference}/lines/{line}/settle", {
          params: { path: { reference, line: l.line } },
          body: { by },
        }),
      ),
    onSuccess: () => {
      localStorage.setItem(HANDLE, by);
      refresh();
    },
  });
  const retry = useMutation({
    mutationFn: () =>
      read(
        api.POST("/api/v1/work/{reference}/lines/{line}/retry", {
          params: { path: { reference, line: l.line } },
          body: {},
        }),
      ),
    onSuccess: refresh,
  });
  const open = l.notes.length > 0 && !l.settled_at;
  return (
    <li className="card">
      <p className="visit-head">
        <span className="meta">
          {t.work.lineHead.line} {l.line}
        </span>{" "}
        <Link to="/geraet/$key" params={{ key: l.device }} search={(s) => s} className="mono">
          {l.number ?? l.device}
        </Link>{" "}
        {l.state && <WorkState state={l.state} />}
        {l.done_on && <span className="meta"> · {day(l.done_on)}</span>}
      </p>
      {l.notes.length > 0 && (
        <ul className="work-notes">
          {l.notes.map((n) => (
            <li key={n.code}>
              <FindingMark code="auftrag" /> {n.text}
            </li>
          ))}
        </ul>
      )}
      {l.settled_at && l.settled_by && (
        <p className="meta">{t.work.settled(l.settled_by, instant(l.settled_at))}</p>
      )}
      {open && (
        <Form
          className="commit-form"
          onSubmit={(e) => {
            e.preventDefault();
            settle.mutate();
          }}
        >
          <TextField className="field" value={by} onChange={setBy} isRequired maxLength={64}>
            <Label>{t.work.by}</Label>
            <Input />
            <Text slot="description" className="meta">
              {t.work.settleHint}
            </Text>
          </TextField>
          <Button
            type="submit"
            className="button"
            isDisabled={settle.isPending || by.trim() === ""}
          >
            {t.work.settle}
          </Button>
          {l.state === "completed" && (
            <Button
              className="button quiet"
              isDisabled={retry.isPending}
              onPress={() => retry.mutate()}
            >
              {t.work.retry}
            </Button>
          )}
        </Form>
      )}
      {retry.data && (
        <p className="meta" role="status">
          {t.work.retried(retry.data.recorded)}
        </p>
      )}
      {(settle.error ?? retry.error) && (
        <p className="notice tone-bad boxed" role="alert">
          {(settle.error ?? retry.error)?.message}
        </p>
      )}
    </li>
  );
}

function Json({ value }: { value: unknown }) {
  const [copied, setCopied] = useState(false);
  const text = JSON.stringify(value, null, 2);
  return (
    <details className="work-json">
      <summary>{t.work.json}</summary>
      <Button
        className="button quiet"
        onPress={() =>
          navigator.clipboard.writeText(text).then(() => {
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          })
        }
      >
        {copied ? t.work.copied : t.work.copy}
      </Button>
      <ScrollRegion label={t.work.json}>
        <pre className="mono">{text}</pre>
      </ScrollRegion>
    </details>
  );
}
