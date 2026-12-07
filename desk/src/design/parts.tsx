import type { KeyboardEvent, ReactNode } from "react";
import { Problem, type Schemas } from "../api/client.ts";
import { t } from "../i18n/de.ts";

type Status = Schemas["DeviceStatus"];

const TONE: Record<Status, [string, string]> = {
  valid: ["good", "✓"],
  expiring: ["warn", "!"],
  expired: ["bad", "✕"],
  "ended-early": ["bad", "⊘"],
  "no-frist": ["muted", "–"],
};

/** A status: a word, an icon and a tint, never colour alone. */
export function StatusBadge({ status }: { status: Status }) {
  const [tone, icon] = TONE[status];
  return (
    <span className={`badge tone-${tone}`}>
      <span className="icon" aria-hidden="true">
        {icon}
      </span>
      {t.status[status]}
    </span>
  );
}

export function toneOf(status: Status): [string, string] {
  return TONE[status];
}

export function Head(props: {
  kicker?: string;
  title: ReactNode;
  lead?: ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="head">
      {props.kicker && <p className="kicker">{props.kicker}</p>}
      <h1 className={props.mono ? "mono wrap" : undefined}>{props.title}</h1>
      {props.lead && <p className="lead">{props.lead}</p>}
    </div>
  );
}

/** What a query shows while it has no answer: a placeholder, or the problem. */
export function Pending(props: { error: unknown; retry: () => void }) {
  if (!props.error) {
    return (
      <div className="skeleton" role="status" aria-label={t.loading}>
        <span className="sr">{t.loading}</span>
      </div>
    );
  }
  const message =
    props.error instanceof Problem && props.error.message
      ? props.error.message
      : t.error.unavailable;
  return (
    <div className="empty" role="alert">
      <p className="empty-title">{t.error.title}</p>
      <p>{message}</p>
      <button type="button" className="button" onClick={props.retry}>
        {t.error.retry}
      </button>
    </div>
  );
}

/** A table that may scroll sideways: a named region a keyboard can reach and scroll. */
export function ScrollRegion(props: {
  label?: string;
  labelledBy?: string;
  children: ReactNode;
  onKeyDown?: (e: KeyboardEvent<HTMLElement>) => void;
}) {
  return (
    <section
      className="scroll"
      aria-label={props.label}
      aria-labelledby={props.labelledBy}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling region must be reachable by keyboard
      tabIndex={0}
      onKeyDown={props.onKeyDown}
    >
      {props.children}
    </section>
  );
}
