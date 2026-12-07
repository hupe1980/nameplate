import { Link, Outlet, useSearch } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { instant } from "../format/format.ts";
import { t } from "../i18n/de.ts";
import { CommandPalette } from "./CommandPalette.tsx";
import { TimeBar } from "./TimeBar.tsx";

export function Shell() {
  const { known_at } = useSearch({ strict: false });
  const [searching, setSearching] = useState(false);

  // ⌘K or Ctrl+K anywhere, / when not typing: the search.
  useEffect(() => {
    const open = (e: KeyboardEvent) => {
      const typing =
        e.target instanceof HTMLElement &&
        e.target.closest("input, textarea, [contenteditable], [role=spinbutton]");
      if ((e.key === "k" && (e.metaKey || e.ctrlKey)) || (e.key === "/" && !typing)) {
        e.preventDefault();
        setSearching(true);
      }
    };
    addEventListener("keydown", open);
    return () => removeEventListener("keydown", open);
  }, []);

  return (
    <>
      <a className="skip" href="#main">
        {t.skip}
      </a>
      <header className="bar">
        <Link to="/" className="brand">
          <span className="brand-plate" aria-hidden="true" />
          {t.brand}
        </Link>
        <nav className="nav" aria-label={t.nav.label}>
          <Link to="/" activeOptions={{ exact: true, includeSearch: false }}>
            {t.nav.horizon}
          </Link>
          <Link to="/faellig" activeOptions={{ includeSearch: false }}>
            {t.nav.due}
          </Link>
        </nav>
        <button type="button" className="search-open" onClick={() => setSearching(true)}>
          <span>{t.search.placeholder}</span>
          <kbd>⌘K</kbd>
        </button>
      </header>
      <TimeBar />
      {known_at && (
        <div className="notice tone-info" role="status">
          <span className="icon" aria-hidden="true">
            ◷
          </span>
          <p>
            {t.time.travelling(instant(known_at))} {t.time.listsNow}
          </p>
        </div>
      )}
      <main id="main" tabIndex={-1}>
        <Outlet />
      </main>
      <footer className="foot">
        <p>
          {t.footer} <a href="https://hupe1980.github.io/nameplate/docs/desk/">{t.footerLink}</a>
        </p>
      </footer>
      <CommandPalette open={searching} onOpenChange={setSearching} />
    </>
  );
}
