// The due list: what ends when, oldest first, a page at a time as nameplated orders it.

import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { Button, Switch, Tag, TagGroup, TagList } from "react-aria-components";
import { api, read } from "../api/client.ts";
import { Head, Pending, ScrollRegion, StatusBadge } from "../design/parts.tsx";
import { count, day } from "../format/format.ts";
import { t } from "../i18n/de.ts";

const route = getRouteApi("/faellig");

export function DueView() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const { on, overdue, year, bauart, stock } = search;
  const pages = useInfiniteQuery({
    queryKey: ["due", on, overdue, year, bauart, stock],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      read(
        api.GET("/api/v1/due", {
          params: { query: { on, overdue, year, bauart, stock, cursor: pageParam, limit: 50 } },
        }),
      ),
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  // The Bauart's name for its chip comes from the horizon, which is cached already.
  const horizon = useQuery({
    queryKey: ["horizon", on],
    queryFn: () => read(api.GET("/api/v1/horizon", { params: { query: { on } } })),
    enabled: !!bauart,
  });
  const named = horizon.data?.rows.find((r) => r.bauart === bauart)?.designation;

  const first = pages.data?.pages[0];
  if (!pages.data || !first) return <Pending error={pages.error} retry={() => pages.refetch()} />;
  const items = pages.data.pages.flatMap((p) => p.items);
  const title = overdue ? t.due.overdue : year ? t.due.year(year) : t.due.next;
  const drop = (keys: Iterable<unknown>) =>
    navigate({
      search: (p) => {
        const next = { ...p };
        for (const k of keys)
          if (k === "bauart" || k === "year" || k === "overdue") next[k] = undefined;
        return next;
      },
    });

  const chips = [
    ...(bauart ? [{ id: "bauart" as const, label: t.due.bauart(named ?? "…") }] : []),
    ...(year ? [{ id: "year" as const, label: t.due.yearChip(year) }] : []),
    ...(overdue ? [{ id: "overdue" as const, label: t.due.overdueChip }] : []),
  ];

  return (
    <>
      <Head title={title} lead={t.due.lead(day(first.until), day(first.as_of.on))} />
      <div className="chips">
        {chips.length > 0 && (
          <TagGroup aria-label={t.due.filters} onRemove={drop}>
            <TagList items={chips}>
              {(c) => (
                <Tag id={c.id} textValue={c.label}>
                  {c.label}
                  <Button slot="remove" aria-label={t.due.removeFilter(c.label)}>
                    ✕
                  </Button>
                </Tag>
              )}
            </TagList>
          </TagGroup>
        )}
        <Switch
          isSelected={!!stock}
          onChange={(v) => navigate({ search: (p) => ({ ...p, stock: v || undefined }) })}
        >
          <span className="indicator" aria-hidden="true" />
          {t.due.stock}
        </Switch>
      </div>
      {items.length === 0 ? (
        <div className="empty">
          <p className="empty-title">{t.due.empty}</p>
          <p>
            {t.due.emptyLead} <Link to="/">{t.error.home}</Link>
          </p>
        </div>
      ) : (
        <>
          <ScrollRegion label={t.due.table}>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">{t.due.columns.due}</th>
                  <th scope="col">{t.due.columns.device}</th>
                  <th scope="col">{t.due.columns.bauart}</th>
                  <th scope="col">{t.due.columns.place}</th>
                  <th scope="col">{t.due.columns.status}</th>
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
                    <td>{r.bauart}</td>
                    <td>
                      {r.place ? (
                        <>
                          <Link to="/platz/$key" params={{ key: r.place }} className="mono">
                            {r.place}
                          </Link>
                          <span className="meta"> · {t.role[r.role ?? ""] ?? r.role}</span>
                        </>
                      ) : (
                        <span className="meta">{t.due.inStock}</span>
                      )}
                    </td>
                    <td>
                      <StatusBadge status={r.status} />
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
                {t.due.more}
              </Button>
            )}
            <span className="meta" role="status">
              {t.due.shown(count(items.length))}
            </span>
          </div>
        </>
      )}
    </>
  );
}
