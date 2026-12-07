// ⌘K: type any identity and press Enter, or pick where to go.

import { useNavigate, useSearch } from "@tanstack/react-router";
import { useState } from "react";
import {
  Autocomplete,
  Dialog,
  Header,
  Input,
  Menu,
  MenuItem,
  MenuSection,
  Modal,
  ModalOverlay,
  SearchField,
  useFilter,
} from "react-aria-components";
import { api, read } from "../api/client.ts";
import { year } from "../format/format.ts";
import { dueIn, overdue } from "../format/query.ts";
import { t } from "../i18n/de.ts";

export function CommandPalette(props: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const navigate = useNavigate();
  const { on } = useSearch({ strict: false });
  const [query, setQuery] = useState("");
  const [note, setNote] = useState<string>(t.search.hint);
  const { contains } = useFilter({ sensitivity: "base" });
  const thisYear = on
    ? year(on)
    : new Intl.DateTimeFormat("de-DE", { year: "numeric", timeZone: "Europe/Berlin" }).format();

  const close = () => {
    props.onOpenChange(false);
    setQuery("");
    setNote(t.search.hint);
  };

  // A colon or a leading minus is the query grammar: that is a list, not one identity.
  const isQuery = (q: string) => /:/.test(q) || q.trim().startsWith("-");

  async function find(q: string) {
    close();
    await navigate({ to: "/geraete", search: (p) => ({ ...p, q: q.trim() }) });
  }

  async function open(q: string) {
    const key = q.trim();
    if (!key) return;
    if (isQuery(key)) return find(key);
    setNote(t.search.searching);
    try {
      const found = await read(api.GET("/api/v1/search", { params: { query: { q: key } } }));
      if (found.device) {
        close();
        await navigate({ to: "/geraet/$key", params: { key: found.device } });
      } else if (found.place) {
        close();
        await navigate({ to: "/platz/$key", params: { key: found.place } });
      } else {
        setNote(t.search.nothing(key));
      }
    } catch {
      setNote(t.error.unavailable);
    }
  }

  const jumps = [
    { id: "horizon", label: t.nav.horizon, go: () => navigate({ to: "/" }) },
    { id: "findings", label: t.nav.findings, go: () => navigate({ to: "/befunde" }) },
    { id: "devices", label: t.nav.devices, go: () => navigate({ to: "/geraete" }) },
    { id: "import", label: t.nav.import, go: () => navigate({ to: "/abgleich" }) },
    {
      id: "overdue",
      label: t.search.overdue,
      go: () => navigate({ to: "/geraete", search: (p) => ({ ...p, q: overdue }) }),
    },
    {
      id: "year",
      label: t.search.thisYear(Number(thisYear)),
      go: () => navigate({ to: "/geraete", search: (p) => ({ ...p, q: dueIn(Number(thisYear)) }) }),
    },
    {
      id: "now",
      label: t.search.now,
      go: () =>
        navigate({
          to: ".",
          search: (p) => ({ ...p, on: undefined, known_at: undefined }) as never,
        }),
    },
  ];

  return (
    <ModalOverlay
      isDismissable
      isOpen={props.open}
      onOpenChange={(o) => (o ? props.onOpenChange(true) : close())}
    >
      <Modal>
        <Dialog className="palette" aria-label={t.search.label}>
          <Autocomplete
            inputValue={query}
            onInputChange={setQuery}
            filter={(text, input) => contains(text, input)}
          >
            <SearchField aria-label={t.search.label} autoFocus onSubmit={open}>
              <Input placeholder={t.search.placeholder} />
            </SearchField>
            <Menu
              onAction={(id) => {
                if (id === "open") return void open(query);
                if (id === "find") return void find(query);
                const j = jumps.find((x) => x.id === id);
                if (j) {
                  close();
                  void j.go();
                }
              }}
            >
              {query.trim() !== "" && (
                <MenuSection>
                  {isQuery(query) ? (
                    <MenuItem id="find" textValue={query}>
                      <span>
                        {t.search.find}: <strong className="mono">{query}</strong>
                      </span>
                      <kbd>↵</kbd>
                    </MenuItem>
                  ) : (
                    <MenuItem id="open" textValue={query}>
                      <span>
                        {t.search.go}: <strong>{query}</strong>
                      </span>
                      <kbd>↵</kbd>
                    </MenuItem>
                  )}
                </MenuSection>
              )}
              <MenuSection>
                <Header>{t.search.actions}</Header>
                {jumps.map((j) => (
                  <MenuItem key={j.id} id={j.id} textValue={j.label}>
                    {j.label}
                  </MenuItem>
                ))}
              </MenuSection>
            </Menu>
          </Autocomplete>
          <p className="palette-note" role="status">
            {note === t.search.hint && isQuery(query) ? t.search.findHint : note}
          </p>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
