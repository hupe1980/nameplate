// What a model proposed, marked as such until a person confirms it (Art. 50 KI-Verordnung):
// its own colour, the model's name, the disclosure. Without a model the desk shows no AI
// affordance at all; `useModel` says which there are.

import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { api, read, type Schemas } from "../api/client.ts";
import { t } from "../i18n/de.ts";

/** The configured model's kinds of proposal; none without a model. */
export function useModel() {
  const caps = useQuery({
    queryKey: ["proposals"],
    queryFn: () => read(api.GET("/api/v1/proposals")),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  const kinds = new Set(caps.data?.kinds ?? []);
  return { name: caps.data?.model ?? null, can: (kind: string) => kinds.has(kind) };
}

export function AiNote(props: {
  generated: Schemas["Generated"];
  title?: string;
  children?: ReactNode;
}) {
  return (
    <section className="ai-note" aria-label={props.title ?? t.ai.proposal}>
      <p className="ai-note-head">
        <strong>✦ {props.title ?? t.ai.proposal}</strong>
        <span className="mono">{props.generated.model}</span>
      </p>
      {props.children}
      <p className="ai-note-disclosure">{props.generated.disclosure}</p>
    </section>
  );
}

/** A refused proposal: the service's sentence, in the AI colour, never as a state. */
export function AiRefusal({ error }: { error: unknown }) {
  if (!error) return null;
  const message = error instanceof Error && error.message ? error.message : t.ai.failed;
  return (
    <p className="notice tone-ai boxed" role="alert">
      <span className="icon" aria-hidden="true">
        ✦
      </span>{" "}
      {message}
    </p>
  );
}
