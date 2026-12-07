// A place: what is installed there on the Stichtag, and who was there before.

import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { api, read, type Schemas } from "../api/client.ts";
import { Head, Pending, ScrollRegion } from "../design/parts.tsx";
import { count, day } from "../format/format.ts";
import { t } from "../i18n/de.ts";

const route = getRouteApi("/platz/$key");

export function PlaceView() {
  const { key } = route.useParams();
  const { on, known_at } = route.useSearch();
  const q = useQuery({
    queryKey: ["place", key, on, known_at],
    queryFn: () =>
      read(api.GET("/api/v1/places/{key}", { params: { path: { key }, query: { on, known_at } } })),
  });
  if (!q.data) return <Pending error={q.error} retry={() => q.refetch()} />;
  const p = q.data;
  return (
    <>
      <Head
        kicker={p.kind === "melo" ? t.place.melo : t.place.site}
        title={p.place}
        mono
        lead={
          p.building ? (
            <>
              {t.place.building} <span className="mono">{p.building}</span>
            </>
          ) : undefined
        }
      />
      <section className="card" aria-labelledby="now">
        <h2 id="now">{t.place.now(day(p.as_of.on))}</h2>
        {p.now.length === 0 ? (
          <p>{t.place.nothing}</p>
        ) : (
          <ul className="roles">
            {p.now.map((s) => (
              <li key={s.device} className="role">
                <span className="meta">{t.role[s.role] ?? s.role}</span>{" "}
                <Link to="/geraet/$key" params={{ key: s.device }} className="mono">
                  {s.number}
                </Link>{" "}
                <span className="meta">{t.device.since(day(s.from))}</span>
              </li>
            ))}
          </ul>
        )}
      </section>
      {p.building && (
        <section aria-labelledby="house">
          <h2 id="house">{t.place.neighbours(count(p.neighbours.length))}</h2>
          {p.neighbours.length === 0 ? (
            <p>{t.place.alone}</p>
          ) : (
            <ul className="neighbours">
              {p.neighbours.map((n) => (
                <li key={n}>
                  <Link to="/platz/$key" params={{ key: n }} className="mono">
                    {n}
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
      <section aria-labelledby="history">
        <h2 id="history">{t.place.history}</h2>
        {p.history.length === 0 ? <p>{t.place.never}</p> : <History slots={p.history} />}
      </section>
    </>
  );
}

function History({ slots }: { slots: Schemas["Slot"][] }) {
  return (
    <ScrollRegion label={t.place.history}>
      <table className="list">
        <thead>
          <tr>
            <th scope="col">{t.place.columns.from}</th>
            <th scope="col">{t.place.columns.until}</th>
            <th scope="col">{t.place.columns.role}</th>
            <th scope="col">{t.place.columns.device}</th>
          </tr>
        </thead>
        <tbody>
          {slots.map((s) => (
            <tr key={`${s.device}-${s.from}`}>
              <td className="num">{day(s.from)}</td>
              <td className="num">
                {s.until ? day(s.until) : <span className="meta">{t.place.today}</span>}
              </td>
              <td>{t.role[s.role] ?? s.role}</td>
              <td>
                <Link to="/geraet/$key" params={{ key: s.device }} className="mono">
                  {s.number}
                </Link>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </ScrollRegion>
  );
}
