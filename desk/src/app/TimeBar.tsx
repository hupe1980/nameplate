// The two dates. The Stichtag is a day; the Kenntnisstand an instant, shown and chosen
// in Berlin. Both live in the URL; changing one navigates.

import {
  type DateValue,
  parseAbsolute,
  parseDate,
  type ZonedDateTime,
} from "@internationalized/date";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useSyncExternalStore } from "react";
import {
  Button,
  Calendar,
  CalendarCell,
  CalendarGrid,
  DateInput,
  DatePicker,
  DateSegment,
  Dialog,
  Group,
  Heading,
  Label,
  Popover,
} from "react-aria-components";
import { serverToday } from "../api/client.ts";
import { t } from "../i18n/de.ts";

const BERLIN = "Europe/Berlin";

export function Picker<T extends DateValue>(props: {
  label: string;
  value: T | null;
  onChange: (v: T | null) => void;
  granularity?: "day" | "minute";
  placeholder?: T;
}) {
  return (
    <DatePicker
      className="field"
      value={props.value}
      onChange={(v) => props.onChange(v as T | null)}
      granularity={props.granularity ?? "day"}
      hideTimeZone
      shouldForceLeadingZeros
      {...(props.placeholder ? { placeholderValue: props.placeholder } : {})}
    >
      <Label>{props.label}</Label>
      <Group>
        <DateInput>{(segment) => <DateSegment segment={segment} />}</DateInput>
        <Button aria-label={`${props.label}: Kalender`}>▾</Button>
      </Group>
      <Popover>
        <Dialog>
          <Calendar>
            <header>
              <Button slot="previous">‹</Button>
              <Heading />
              <Button slot="next">›</Button>
            </header>
            <CalendarGrid>{(date) => <CalendarCell date={date} />}</CalendarGrid>
          </Calendar>
        </Dialog>
      </Popover>
    </DatePicker>
  );
}

export function TimeBar() {
  const navigate = useNavigate();
  const { on, known_at } = useSearch({ strict: false });
  const set = (patch: { on?: string | undefined; known_at?: string | undefined }) =>
    navigate({ to: ".", search: (prev) => ({ ...prev, ...patch }) as never, replace: true });

  // Without a chosen Stichtag the picker shows the day the server answers for.
  const today = useSyncExternalStore(serverToday.subscribe, serverToday.get);
  const shown = on ?? today;
  const day = shown ? parseDate(shown) : null;
  const known: ZonedDateTime | null = known_at ? parseAbsolute(known_at, BERLIN) : null;

  return (
    <section className="timebar" aria-label={t.time.label}>
      <Picker
        label={t.time.on}
        value={day}
        onChange={(v) => set({ on: v ? v.toString() : undefined })}
      />
      <Picker
        label={t.time.knownAt}
        value={known}
        granularity="minute"
        onChange={(v) => set({ known_at: v ? v.toAbsoluteString() : undefined })}
      />
      {(on || known_at) && (
        <button
          type="button"
          className="link-button"
          onClick={() => set({ on: undefined, known_at: undefined })}
        >
          {t.time.reset}
        </button>
      )}
    </section>
  );
}
