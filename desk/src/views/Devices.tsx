// The devices: one line of query in the address, the matches by due day, a page at a time
// as nameplated orders them. The server reads the query; the desk shows what it read as
// chips, and a refusal where it starts.

import { useInfiniteQuery, useMutation } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import {
  Button,
  Disclosure,
  DisclosurePanel,
  Heading,
  Input,
  Label,
  SearchField,
  Tag,
  TagGroup,
  TagList,
} from "react-aria-components";
import { api, Problem, read, type Schemas } from "../api/client.ts";
import { AiNote, AiRefusal, useModel } from "../design/AiNote.tsx";
import { FindingMark, Head, Pending, ScrollRegion, StatusBadge } from "../design/parts.tsx";
import { count, day, monthShort } from "../format/format.ts";
import { at, without } from "../format/query.ts";
import { t } from "../i18n/de.ts";

const route = getRouteApi("/geraete");

export function DevicesView() {
  const { on, q = "" } = route.useSearch();
  const navigate = route.useNavigate();
  const [draft, setDraft] = useState(q);
  useEffect(() => setDraft(q), [q]);
  const ask = (next: string) =>
    navigate({ search: (p) => ({ ...p, q: next.trim() === "" ? undefined : next.trim() }) });
  // Fragen: the model writes the query, the parser reads it, the chips show what it read.
  const model = useModel();
  const [asked, setAsked] = useState<Schemas["QueryProposal"] | null>(null);
  const question = useMutation({
    mutationFn: (text: string) =>
      read(api.POST("/api/v1/proposals/query", { body: { question: text } })),
    onSuccess: (p) => {
      setAsked(p);
      void ask(p.query);
    },
  });

  const pages = useInfiniteQuery({
    queryKey: ["devices", on, q],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      read(
        api.GET("/api/v1/devices", {
          params: { query: { q: q || undefined, on, cursor: pageParam, limit: 50 } },
        }),
      ),
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    // A refusal or a query past its time limit would only come back the same.
    retry: (n, e) =>
      !(e instanceof Problem && (e.status < 500 || e.code === "query-too-slow")) && n < 1,
    // A refused query must not keep showing the last answer as if it were this one's.
    placeholderData: (prev, prevQuery) => (prevQuery?.queryKey[2] === q ? prev : undefined),
  });
  const refusal =
    pages.error instanceof Problem && pages.error.code === "query-invalid" ? pages.error : null;

  const first = pages.data?.pages[0];
  const items = pages.data?.pages.flatMap((p) => p.items) ?? [];
  const total = first?.total ?? undefined;

  return (
    <>
      <Head
        title={t.devices.title}
        lead={
          first &&
          (q
            ? t.devices.lead(count(total ?? items.length), day(first.as_of.on))
            : t.devices.leadAll(day(first.as_of.on)))
        }
      />
      <search>
        <form
          className="query"
          onSubmit={(e) => {
            e.preventDefault();
            void ask(draft);
          }}
        >
          <SearchField
            value={draft}
            onChange={setDraft}
            // The field takes Enter itself; the button submits the form.
            onSubmit={(v) => void ask(v)}
            className="query-field"
            isInvalid={!!refusal}
            {...(refusal ? { "aria-describedby": "query-refusal" } : {})}
          >
            <Label>{t.devices.query}</Label>
            <div className="query-row">
              <Input
                placeholder={t.devices.placeholder}
                spellCheck={false}
                autoCapitalize="off"
                autoCorrect="off"
                maxLength={1000}
              />
              {/* slot={null}: inside a SearchField a Button is its clear button otherwise. */}
              <Button slot={null} type="submit" className="button primary">
                {t.devices.find}
              </Button>
              {model.can("query") && (
                <Button
                  slot={null}
                  className="button ai"
                  isDisabled={question.isPending || draft.trim() === ""}
                  onPress={() => question.mutate(draft)}
                >
                  ✦ {question.isPending ? t.ai.asking : t.ai.ask}
                </Button>
              )}
            </div>
            {model.can("query") && <p className="meta field-hint">{t.ai.askHint}</p>}
          </SearchField>
        </form>
      </search>
      <AiRefusal error={question.error} />
      {asked && asked.query === q && (
        <AiNote generated={asked.generated}>
          <p>
            {t.ai.asked(asked.question)} {t.ai.askedCheck}
          </p>
        </AiNote>
      )}
      {refusal ? (
        <Refusal
          q={q}
          problem={refusal}
          ask={ask}
          {...(model.can("query") ? { question: () => question.mutate(q) } : {})}
        />
      ) : (
        first &&
        first.terms.length > 0 && (
          <div className="chips">
            <TagGroup
              aria-label={t.devices.terms}
              onRemove={(keys) => {
                const i = Number([...keys][0]);
                void ask(without(first.terms, i));
              }}
            >
              <TagList items={first.terms.map((term, i) => ({ id: i, term }))}>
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
            {first.terms.length > 1 && (
              <Button className="link-button" onPress={() => void ask("")}>
                {t.devices.clear}
              </Button>
            )}
          </div>
        )
      )}
      <Help />
      {refusal ? null : !pages.data || !first ? (
        <Pending error={pages.error} retry={() => pages.refetch()} />
      ) : items.length === 0 ? (
        <div className="empty">
          <p className="empty-title">{t.devices.empty}</p>
          <p>{t.devices.emptyLead}</p>
        </div>
      ) : (
        <>
          <ScrollRegion label={t.devices.table}>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">{t.devices.columns.due}</th>
                  <th scope="col">{t.devices.columns.device}</th>
                  <th scope="col">{t.devices.columns.bauart}</th>
                  <th scope="col">{t.devices.columns.place}</th>
                  <th scope="col">{t.devices.columns.status}</th>
                  <th scope="col">{t.devices.columns.findings}</th>
                  <th scope="col">{t.devices.columns.plan}</th>
                </tr>
              </thead>
              <tbody>
                {items.map((r) => (
                  <tr key={r.device}>
                    <td className="num">{day(r.due)}</td>
                    <td>
                      <Link to="/geraet/$key" params={{ key: r.device }} className="mono">
                        {r.number}
                      </Link>
                    </td>
                    <td>
                      {r.bauart}
                      <span className="meta"> · {r.flag}</span>
                    </td>
                    <td>
                      {r.place ? (
                        <>
                          <Link to="/platz/$key" params={{ key: r.place }} className="mono">
                            {r.place}
                          </Link>
                          <span className="meta"> · {t.role[r.role ?? ""] ?? r.role}</span>
                        </>
                      ) : (
                        <span className="meta">{t.devices.inStock}</span>
                      )}
                    </td>
                    <td>
                      <StatusBadge status={r.status} />
                    </td>
                    <td>
                      <span className="marks">
                        {r.findings.map((c) => (
                          <FindingMark key={c} code={c} />
                        ))}
                      </span>
                    </td>
                    <td>
                      {r.planned && (
                        <Link
                          to="/plaene/$id"
                          params={{ id: r.planned.plan }}
                          className={r.planned.done ? "meta" : undefined}
                        >
                          {t.plans.listPlanned(
                            r.planned.plan,
                            r.planned.month ? monthShort(r.planned.month) : t.plans.noMonth,
                          )}
                          {r.planned.done && ` · ${t.plans.deviceDone}`}
                        </Link>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
          <div className="more">
            {pages.hasNextPage && (
              <Button
                className="button"
                isDisabled={pages.isFetchingNextPage}
                onPress={() => pages.fetchNextPage()}
              >
                {t.devices.more}
              </Button>
            )}
            <span className="meta" role="status">
              {t.devices.shown(
                count(items.length),
                total != null && total !== items.length ? count(total) : undefined,
              )}
            </span>
          </div>
        </>
      )}
    </>
  );
}

/** A refused query: the sentence, the query with the place it fails marked, and a fix. */
function Refusal(props: {
  q: string;
  problem: Problem;
  ask: (q: string) => void;
  question?: () => void;
}) {
  const { q, problem } = props;
  const where = problem.position ? at(q, problem.position) : null;
  return (
    <div className="notice tone-bad refusal" id="query-refusal" role="alert">
      <span className="icon" aria-hidden="true">
        ✕
      </span>
      <div>
        <p className="refusal-title">
          {t.devices.refused}
          {problem.position ? ` · ${t.devices.at(problem.position)}` : ""}
        </p>
        <p>{problem.message}</p>
        {where && (
          <p className="refusal-query mono">
            {where.before}
            <mark>{where.word || " "}</mark>
            {where.after}
          </p>
        )}
        {problem.hint && where && (
          <Button
            className="button"
            onPress={() => props.ask(`${where.before}${problem.hint}${where.after}`)}
          >
            {t.devices.meant(problem.hint)}
          </Button>
        )}
        {props.question && (
          <Button className="button ai" onPress={props.question}>
            ✦ {t.ai.askRefused}
          </Button>
        )}
      </div>
    </div>
  );
}

/** The grammar on one card, every example a link. */
function Help() {
  return (
    <Disclosure className="react-aria-Disclosure help">
      <Heading>
        <Button slot="trigger">{t.devices.help}</Button>
      </Heading>
      <DisclosurePanel>
        <p>{t.devices.helpLead}</p>
        <dl className="grammar">
          {t.devices.keys.map(([k, v]) => (
            <div key={k}>
              <dt className="mono">{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
        <ul className="examples">
          {t.devices.examples.map(([q, what]) => (
            <li key={q}>
              <Link to="/geraete" search={(p) => ({ ...p, q })} className="example mono">
                {q}
              </Link>
              <span className="meta"> {what}</span>
            </li>
          ))}
        </ul>
      </DisclosurePanel>
    </Disclosure>
  );
}
