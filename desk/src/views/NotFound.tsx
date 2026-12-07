import { Link } from "@tanstack/react-router";
import { Head } from "../design/parts.tsx";
import { t } from "../i18n/de.ts";

export function NotFound() {
  return (
    <div className="empty">
      <Head title={t.error.notFound} />
      <p>
        <Link to="/">{t.error.home}</Link>
      </p>
    </div>
  );
}
