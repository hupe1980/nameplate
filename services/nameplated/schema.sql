-- The register store. Applied by the owner role; nameplated runs as nameplate_app.
--
-- `fact` is the history: INSERT-only for the runtime role, and a trigger refuses UPDATE,
-- DELETE and TRUNCATE for everyone (SR-001). Everything else is a projection of it that
-- `nameplated` keeps in step inside the transaction that records the fact, and can rebuild.
-- `installation` is bitemporal: `valid` is the Stichtag axis, `recorded` the Kenntnisstand
-- axis; a row is never deleted, only its `recorded` range closed (SR-002).

CREATE EXTENSION IF NOT EXISTS btree_gist;

-- One row: the last record time. `SELECT … FOR UPDATE` serialises writers.
CREATE TABLE clock (
    singleton     boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    last_recorded timestamptz NOT NULL
);
INSERT INTO clock (last_recorded) VALUES ('1900-01-01T00:00:00Z');

-- Record time only moves forward (SR-008), whoever writes it.
CREATE FUNCTION clock_forward() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.last_recorded < OLD.last_recorded THEN
        RAISE EXCEPTION 'clock: record time only moves forward' USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER clock_forward BEFORE UPDATE ON clock FOR EACH ROW EXECUTE FUNCTION clock_forward();

CREATE TABLE fact (
    id          uuid PRIMARY KEY,
    recorded_at timestamptz NOT NULL,
    effective   date NOT NULL,
    source      text NOT NULL CHECK (length(source) BETWEEN 1 AND 64),
    kind        text NOT NULL,
    device_id   uuid,
    bauart_id   uuid,
    corrects    uuid REFERENCES fact (id),
    body        jsonb NOT NULL,
    CHECK ((device_id IS NULL) <> (bauart_id IS NULL))
);
CREATE INDEX fact_device ON fact (device_id, recorded_at) WHERE device_id IS NOT NULL;
CREATE INDEX fact_bauart ON fact (bauart_id, recorded_at) WHERE bauart_id IS NOT NULL;
CREATE INDEX fact_recorded ON fact (recorded_at);

CREATE FUNCTION fact_is_history() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'facts are history: % refused', TG_OP USING ERRCODE = 'insufficient_privilege';
END $$;
CREATE TRIGGER fact_append_only BEFORE UPDATE OR DELETE ON fact
    FOR EACH ROW EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER fact_no_truncate BEFORE TRUNCATE ON fact
    FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();

CREATE TABLE bauart (
    id          uuid PRIMARY KEY,
    flag        char(3) NOT NULL,
    designation text NOT NULL,
    approval    text,
    content     jsonb NOT NULL,
    -- The Anlage 7 row, for `zeile:` and `sparte:` in a query.
    row         text GENERATED ALWAYS AS (content ->> 'row') STORED,
    CONSTRAINT bauart_known UNIQUE NULLS NOT DISTINCT (flag, designation, approval)
);

CREATE TABLE device (
    id               uuid PRIMARY KEY,
    bauart_id        uuid NOT NULL REFERENCES bauart (id),
    flag             char(3) NOT NULL,
    serial           text NOT NULL,
    number           text NOT NULL,
    din              text,
    received         date NOT NULL,
    retired          date,
    disposed         date,
    CONSTRAINT device_known UNIQUE (flag, serial),
    CONSTRAINT identification_taken UNIQUE (din)
);
CREATE UNIQUE INDEX number_taken ON device (number) WHERE disposed IS NULL;
CREATE INDEX device_bauart ON device (bauart_id);

CREATE TABLE external_id (
    device_id uuid NOT NULL REFERENCES device (id),
    owner     text NOT NULL,
    kind      text NOT NULL,
    id        text NOT NULL,
    CONSTRAINT external_id_taken PRIMARY KEY (owner, kind, id)
);
CREATE INDEX external_id_device ON external_id (device_id);

CREATE TABLE place (
    id   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    melo text UNIQUE,
    site text UNIQUE,
    -- The house the place is in (the ERP's Anschlussobjekt), as the latest installed fact
    -- or import stated it: an opaque key, never an address. A plan bundles by it.
    building text CHECK (building ~ '^[A-Za-z0-9._/-]{1,64}$'),
    CHECK ((melo IS NULL) <> (site IS NULL))
);
CREATE INDEX place_building ON place (building) WHERE building IS NOT NULL;

CREATE TABLE installation (
    id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    device_id uuid NOT NULL,
    place_id  bigint NOT NULL REFERENCES place (id),
    role      text NOT NULL CHECK (role IN ('meter', 'gateway', 'transformer', 'auxiliary', 'control')),
    valid     daterange NOT NULL CHECK (NOT isempty(valid)),
    recorded  tstzrange NOT NULL,
    fact_id   uuid NOT NULL REFERENCES fact (id),
    -- As currently known, one device per (place, role) per day, and one place per device.
    CONSTRAINT slot_taken EXCLUDE USING gist (place_id WITH =, role WITH =, valid WITH &&)
        WHERE (upper_inf(recorded)),
    CONSTRAINT device_in_two_places EXCLUDE USING gist (device_id WITH =, valid WITH &&)
        WHERE (upper_inf(recorded))
);
CREATE INDEX installation_place ON installation USING gist (place_id, valid, recorded);
CREATE INDEX installation_device ON installation (device_id) WHERE upper_inf(recorded);

-- Only `recorded` may change, and only from open to closed at or after its start (empty
-- when closed at the instant it opened: a later fact recorded at the same time).
CREATE FUNCTION installation_close_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.id, NEW.device_id, NEW.place_id, NEW.role, NEW.valid, NEW.fact_id)
           IS DISTINCT FROM (OLD.id, OLD.device_id, OLD.place_id, OLD.role, OLD.valid, OLD.fact_id)
       OR NOT upper_inf(OLD.recorded)
       OR NOT (isempty(NEW.recorded) OR lower(NEW.recorded) = lower(OLD.recorded)) THEN
        RAISE EXCEPTION 'installation history: only an open recorded range may be closed'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER installation_history BEFORE UPDATE ON installation
    FOR EACH ROW EXECUTE FUNCTION installation_close_only();

-- The Eichfrist of every device, with the digest of its inputs and the rule version.
CREATE TABLE frist (
    device_id      uuid PRIMARY KEY REFERENCES device (id),
    last_day       date,
    ended_early_on date,
    usable_through date,
    due            date,
    rule_version   text NOT NULL,
    digest         char(64) NOT NULL,
    -- Why there is no Frist, as a code: what the checks `no-basis` and `no-start` read.
    gap            text CHECK (gap IN ('no-basis', 'no-start', 'exempt')),
    derivation     jsonb,
    -- Copied from the device, so that the horizon counts one index and joins nothing.
    bauart_id      uuid NOT NULL REFERENCES bauart (id),
    on_books       boolean NOT NULL,
    -- When `due` last changed, under the writers' clock lock: a plan's late visits are those
    -- late at its commit and those whose Frist moved since.
    due_moved      timestamptz NOT NULL DEFAULT clock_timestamp(),
    -- What a lot's members share (GM-VA SPV 5): the year the Frist began, the lot extensions
    -- applied to it in years, and their Losnummern (a JSON array, NULL when none).
    start_year     int2,
    extended       int2 NOT NULL DEFAULT 0 CHECK (extended BETWEEN 0 AND 255),
    lots           jsonb
)
-- The derivation (about 1.4 KB) goes out of line: lists and counts scan narrow rows, and
-- only the device page reads it. Inline, it made the table seven times larger.
WITH (toast_tuple_target = 128);
-- The order of every device list: by due day, none last, then id (keyset paging).
CREATE INDEX frist_due ON frist ((coalesce(due, 'infinity'::date)), device_id);
CREATE INDEX frist_horizon ON frist (bauart_id, due) WHERE on_books;
-- The few devices the checks find beyond the due order: an early end or no Frist at all.
CREATE INDEX frist_unusual ON frist (device_id) WHERE on_books AND (ended_early_on IS NOT NULL OR gap IN ('no-basis', 'no-start'));
CREATE INDEX frist_moved ON frist (due_moved);
-- Candidate lots: devices with a running Frist, by Bauart, prior extensions and end.
CREATE INDEX frist_lot ON frist (bauart_id, extended, last_day) WHERE on_books AND ended_early_on IS NULL AND last_day IS NOT NULL;

-- One row per committed Abgleich: which file, read by which profile, committed by whom.
-- Every fact it recorded has the source `import:<id>`. Digests and counts only: no cell of
-- the file is kept here. History like `fact`.
CREATE TABLE import (
    id             uuid PRIMARY KEY,
    committed_at   timestamptz NOT NULL,
    committed_by   text NOT NULL CHECK (length(committed_by) BETWEEN 1 AND 64),
    profile        text NOT NULL,
    profile_digest char(64) NOT NULL,
    file_digest    char(64) NOT NULL,
    rows           integer NOT NULL CHECK (rows >= 0),
    facts          integer NOT NULL CHECK (facts >= 0),
    counts         jsonb NOT NULL
);
CREATE INDEX import_file ON import (file_digest, committed_at);
CREATE TRIGGER import_append_only BEFORE UPDATE OR DELETE ON import
    FOR EACH ROW EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER import_no_truncate BEFORE TRUNCATE ON import
    FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();

-- The ERP's last stated Eichfrist per device, from the last committed import whose row gave
-- one: a day or a year. It is the ERP's claim, compared with the derived Frist (the Befund
-- `erp-differs`) and never an input to the derivation. A later import replaces it.
CREATE TABLE erp_claim (
    device_id uuid PRIMARY KEY REFERENCES device (id),
    day       date,
    year      int2,
    import_id uuid NOT NULL REFERENCES import (id),
    CHECK ((day IS NULL) <> (year IS NULL))
);

-- The events the register emits (CloudEvents 1.0, `nameplate-events`), appended in the
-- transaction that records their cause: a transactional outbox. `seq` orders them and is
-- the cursor of the feed and of the webhook; every writer holds the clock lock while it
-- appends, so `seq` is commit order and `seq > cursor` never skips an event. History like
-- `fact`: nothing rewrites or deletes one. `data` is `json`, not `jsonb`, so it is sent
-- byte for byte as written.
CREATE TABLE event_outbox (
    seq     bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    id      uuid NOT NULL UNIQUE,
    type    text NOT NULL CHECK (type IN ('de.nameplate.fact.recorded', 'de.nameplate.frist.changed')),
    subject text NOT NULL,
    time    timestamptz NOT NULL,
    data    json NOT NULL
);

CREATE FUNCTION event_is_history() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'events are history: % refused', TG_OP USING ERRCODE = 'insufficient_privilege';
END $$;
CREATE TRIGGER event_append_only BEFORE UPDATE OR DELETE ON event_outbox
    FOR EACH ROW EXECUTE FUNCTION event_is_history();
CREATE TRIGGER event_no_truncate BEFORE TRUNCATE ON event_outbox
    FOR EACH STATEMENT EXECUTE FUNCTION event_is_history();

-- How far the one webhook endpoint has received the events, in order: a cursor into
-- `event_outbox`, so the outbox itself stays append-only. One row; it only moves forward.
CREATE TABLE webhook_delivery (
    singleton     boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    delivered_seq bigint NOT NULL DEFAULT 0 CHECK (delivered_seq >= 0),
    delivered_at  timestamptz,
    attempts      integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    last_error    text
);
INSERT INTO webhook_delivery DEFAULT VALUES;

CREATE FUNCTION webhook_forward() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.delivered_seq < OLD.delivered_seq THEN
        RAISE EXCEPTION 'webhook: the delivery cursor only moves forward' USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER webhook_forward BEFORE UPDATE ON webhook_delivery FOR EACH ROW EXECUTE FUNCTION webhook_forward();

-- Pläne: nameplate's own work product, never facts. A draft holds its settings
-- only; its schedule is computed when read. A commit freezes the schedule into visits and
-- members, gives the plan its number and records sign and time; from then on the plan is
-- never changed, only withdrawn beside it (SR-002 of 005).
CREATE SEQUENCE plan_number AS integer;
CREATE TABLE plan (
    id            uuid PRIMARY KEY,
    number        integer UNIQUE,
    title         text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120 AND title !~ '[[:cntrl:]]'),
    reason        text NOT NULL CHECK (reason IN ('turnuswechsel', 'imsys', 'fernauslesung', 'wartung')),
    scope         text NOT NULL CHECK (char_length(scope) <= 1000),
    start         date NOT NULL CHECK (extract(day FROM start) = 1),
    capacity      integer NOT NULL CHECK (capacity BETWEEN 1 AND 100000),
    compare       integer CHECK (compare BETWEEN 1 AND 100000),
    bundle        boolean NOT NULL,
    target        date,
    notice        date CHECK (reason <> 'imsys' OR notice IS NOT NULL),
    state         text NOT NULL CHECK (state IN ('draft', 'committed', 'withdrawn')),
    changed_at    timestamptz NOT NULL,
    committed_at  timestamptz,
    committed_by  text CHECK (char_length(committed_by) BETWEEN 1 AND 16 AND committed_by !~ '[[:cntrl:]]'),
    withdrawn_at  timestamptz,
    withdrawn_by  text CHECK (char_length(withdrawn_by) BETWEEN 1 AND 16 AND withdrawn_by !~ '[[:cntrl:]]'),
    withdrawn_why text CHECK (char_length(withdrawn_why) BETWEEN 1 AND 500 AND withdrawn_why !~ '[[:cntrl:]]'),
    CHECK ((state = 'draft') = (number IS NULL)),
    CHECK ((state = 'draft') = (committed_at IS NULL) AND (committed_at IS NULL) = (committed_by IS NULL)),
    CHECK ((state = 'withdrawn') = (withdrawn_at IS NOT NULL)
           AND (withdrawn_at IS NULL) = (withdrawn_by IS NULL)
           AND (withdrawn_at IS NULL) = (withdrawn_why IS NULL))
);

-- A committed plan's visits in schedule order: a month, or none when it did not fit.
CREATE TABLE plan_visit (
    plan_id  uuid NOT NULL REFERENCES plan (id),
    n        integer NOT NULL CHECK (n >= 1),
    month    date CHECK (extract(day FROM month) = 1),
    key      text NOT NULL,
    deadline date,
    PRIMARY KEY (plan_id, n)
);

-- The devices a committed plan visits, each once, with its deadline then.
CREATE TABLE plan_member (
    plan_id   uuid NOT NULL,
    visit     integer NOT NULL,
    device_id uuid NOT NULL,
    deadline  date,
    -- Its Frist at the commit: what the horizon counts unless `frist.due_moved` says otherwise.
    due       date,
    PRIMARY KEY (plan_id, device_id),
    FOREIGN KEY (plan_id, visit) REFERENCES plan_visit (plan_id, n)
);
CREATE INDEX plan_member_device ON plan_member (device_id, plan_id);

-- What the runtime role may do with a plan: change and delete a draft; commit it once;
-- withdraw a committed one once. Visits and members are written only into a draft (the
-- commit's own transaction, before the state turns) and never changed after.
CREATE FUNCTION plan_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'plan' THEN
        IF TG_OP = 'DELETE' THEN
            IF OLD.state <> 'draft' THEN
                RAISE EXCEPTION 'plan %: only a draft can be deleted', OLD.id USING ERRCODE = 'insufficient_privilege';
            END IF;
            RETURN OLD;
        END IF;
        IF OLD.state = 'draft' AND NEW.state IN ('draft', 'committed') THEN
            RETURN NEW;
        END IF;
        IF OLD.state = 'committed' AND NEW.state = 'withdrawn'
           AND (NEW.id, NEW.number, NEW.title, NEW.reason, NEW.scope, NEW.start, NEW.capacity, NEW.compare,
                NEW.bundle, NEW.target, NEW.notice, NEW.changed_at, NEW.committed_at, NEW.committed_by)
               IS NOT DISTINCT FROM
               (OLD.id, OLD.number, OLD.title, OLD.reason, OLD.scope, OLD.start, OLD.capacity, OLD.compare,
                OLD.bundle, OLD.target, OLD.notice, OLD.changed_at, OLD.committed_at, OLD.committed_by) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'plan %: a % plan is not changed', OLD.id, OLD.state USING ERRCODE = 'insufficient_privilege';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF (SELECT state FROM plan WHERE id = NEW.plan_id) IS DISTINCT FROM 'draft' THEN
            RAISE EXCEPTION 'plan %: visits are written only at the commit', NEW.plan_id USING ERRCODE = 'insufficient_privilege';
        END IF;
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a committed plan is frozen: % refused', TG_OP USING ERRCODE = 'insufficient_privilege';
END $$;
CREATE TRIGGER plan_guard BEFORE UPDATE OR DELETE ON plan FOR EACH ROW EXECUTE FUNCTION plan_guard();
CREATE TRIGGER plan_visit_frozen BEFORE INSERT OR UPDATE OR DELETE ON plan_visit FOR EACH ROW EXECUTE FUNCTION plan_guard();
CREATE TRIGGER plan_member_frozen BEFORE INSERT OR UPDATE OR DELETE ON plan_member FOR EACH ROW EXECUTE FUNCTION plan_guard();
CREATE TRIGGER plan_no_truncate BEFORE TRUNCATE ON plan FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER plan_visit_no_truncate BEFORE TRUNCATE ON plan_visit FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER plan_member_no_truncate BEFORE TRUNCATE ON plan_member FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();

-- Aufträge (spec 008): a committed plan's visits as `work-request@1` requests, frozen in the
-- commit's transaction, and the field's outcomes. The document is the request byte for
-- byte as it is (or would be) sent; only the sending and outcome columns change, and a state
-- never leaves a terminal one (SR-011, SR-002).
CREATE TABLE work_request (
    reference      text PRIMARY KEY CHECK (reference ~ '^nameplate:plan/P-[0-9]+/[0-9]{4}(-[0-9]+)?$'),
    plan_id        uuid NOT NULL,
    visit          integer NOT NULL,
    part           integer NOT NULL CHECK (part >= 1),
    document       json NOT NULL,
    state          text NOT NULL DEFAULT 'ready' CHECK (state IN ('ready', 'sent', 'withdrawn', 'acknowledged',
                       'rejected', 'pending', 'held', 'inProgress', 'completed', 'partial', 'failed', 'cancelled')),
    state_at       timestamptz NOT NULL,
    attempts       integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt   timestamptz,
    last_error     text CHECK (char_length(last_error) <= 300),
    reason         text CHECK (char_length(reason) <= 300 AND reason !~ '[[:cntrl:]]'),
    work_order     text CHECK (char_length(work_order) <= 128 AND work_order !~ '[[:cntrl:]]'),
    sent_at        timestamptz,
    cancel_by_hand boolean NOT NULL DEFAULT false,
    UNIQUE (plan_id, visit, part),
    FOREIGN KEY (plan_id, visit) REFERENCES plan_visit (plan_id, n)
);
CREATE INDEX work_request_ready ON work_request (plan_id, visit, part) WHERE state = 'ready';
CREATE INDEX work_request_state ON work_request (plan_id, state);

CREATE TABLE work_line (
    reference  text NOT NULL REFERENCES work_request (reference),
    line       text NOT NULL CHECK (line ~ '^[1-9][0-9]?$'),
    device_id  uuid NOT NULL,
    -- Where the line's device was at the commit: where a reported installation goes.
    place      text NOT NULL,
    -- The device's role there: its replacement takes the same one.
    role       text NOT NULL CHECK (role IN ('meter', 'gateway', 'transformer', 'auxiliary', 'control')),
    building   text,
    state      text CHECK (state IN ('acknowledged', 'rejected', 'pending', 'held', 'inProgress', 'completed', 'failed', 'cancelled')),
    done_on    date,
    notes      jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(notes) = 'array'),
    noted_at   timestamptz,
    settled_at timestamptz,
    settled_by text CHECK (char_length(settled_by) BETWEEN 1 AND 64 AND settled_by !~ '[[:cntrl:]]'),
    PRIMARY KEY (reference, line),
    CHECK ((settled_at IS NULL) = (settled_by IS NULL))
);
CREATE INDEX work_line_device ON work_line (device_id);
-- The Befund `auftrag`: lines with notes no person has settled.
CREATE INDEX work_line_open ON work_line (device_id, noted_at) WHERE notes <> '[]' AND settled_at IS NULL;

-- Each outcome event once, by its CloudEvents identity (source, id): history like `fact`.
-- `data` is the outcome without readings (SR-009); the body is kept only as its digest.
CREATE TABLE work_event (
    source      text NOT NULL CHECK (char_length(source) BETWEEN 1 AND 256),
    id          text NOT NULL CHECK (char_length(id) BETWEEN 1 AND 256),
    reference   text NOT NULL REFERENCES work_request (reference),
    state       text NOT NULL,
    at          timestamptz NOT NULL,
    received_at timestamptz NOT NULL,
    data        jsonb NOT NULL,
    body_digest char(64) NOT NULL,
    PRIMARY KEY (source, id)
);
CREATE INDEX work_event_reference ON work_event (reference, received_at);

CREATE FUNCTION work_request_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'UPDATE' THEN
        RAISE EXCEPTION 'work requests are history: % refused', TG_OP USING ERRCODE = 'insufficient_privilege';
    END IF;
    IF (NEW.reference, NEW.plan_id, NEW.visit, NEW.part, NEW.document::text)
           IS DISTINCT FROM (OLD.reference, OLD.plan_id, OLD.visit, OLD.part, OLD.document::text) THEN
        RAISE EXCEPTION 'work request %: the document is frozen', OLD.reference USING ERRCODE = 'insufficient_privilege';
    END IF;
    IF OLD.state IN ('withdrawn', 'rejected', 'completed', 'partial', 'failed', 'cancelled') AND NEW.state <> OLD.state THEN
        RAISE EXCEPTION 'work request %: % is final', OLD.reference, OLD.state USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER work_request_frozen BEFORE UPDATE OR DELETE ON work_request
    FOR EACH ROW EXECUTE FUNCTION work_request_guard();
CREATE TRIGGER work_request_no_truncate BEFORE TRUNCATE ON work_request FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER work_line_no_delete BEFORE DELETE ON work_line FOR EACH ROW EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER work_line_no_truncate BEFORE TRUNCATE ON work_line FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER work_event_append_only BEFORE UPDATE OR DELETE ON work_event
    FOR EACH ROW EXECUTE FUNCTION fact_is_history();
CREATE TRIGGER work_event_no_truncate BEFORE TRUNCATE ON work_event FOR EACH STATEMENT EXECUTE FUNCTION fact_is_history();

-- imsys's latest word on each gateway it operates (spec 009): replaced when a newer one
-- arrives, never a register fact. `identification` is upper-cased; it is DIN 43863-5 when
-- it parses and kept as given otherwise, so it matches no device.
CREATE TABLE gateway_state (
    recipient           text PRIMARY KEY CHECK (recipient ~ '^[0-9a-f]{18}$'),
    identification      text NOT NULL CHECK (char_length(identification) BETWEEN 1 AND 32),
    revision            bigint NOT NULL CHECK (revision >= 1),
    event_time          timestamptz NOT NULL,
    active              boolean NOT NULL,
    tr_edition          text NOT NULL CHECK (tr_edition IN ('1.1', '2.0')),
    certificate_expires timestamptz NOT NULL,
    last_contact        timestamptz,
    read_at             timestamptz,
    manufacturer        text CHECK (char_length(manufacturer) <= 200),
    firmware            text CHECK (char_length(firmware) <= 200),
    firmware_update     text CHECK (char_length(firmware_update) <= 200),
    clock_synchronized  boolean,
    source              text NOT NULL CHECK (char_length(source) BETWEEN 1 AND 256),
    event_id            text NOT NULL CHECK (char_length(event_id) BETWEEN 1 AND 256),
    received_at         timestamptz NOT NULL
);
CREATE INDEX gateway_state_identification ON gateway_state (identification);

-- The wM-Bus meters a gateway hears, replaced with its state (SR-010).
CREATE TABLE gateway_meter (
    recipient text NOT NULL REFERENCES gateway_state (recipient) ON DELETE CASCADE,
    flag      char(3) NOT NULL CHECK (flag ~ '^[A-Z]{3}$'),
    serial    text NOT NULL CHECK (serial ~ '^[0-9]{8}$'),
    last_seen timestamptz NOT NULL,
    PRIMARY KEY (recipient, flag, serial)
);
CREATE INDEX gateway_meter_device ON gateway_meter (flag, serial);

-- The runtime role: history (facts, events) is insert-only, installations may only be
-- closed, the webhook cursor only moves forward.
GRANT USAGE ON SCHEMA public TO nameplate_app;
GRANT SELECT, UPDATE ON clock TO nameplate_app;
GRANT SELECT, INSERT ON fact TO nameplate_app;
GRANT SELECT, INSERT, UPDATE ON installation TO nameplate_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON bauart, device, external_id, frist TO nameplate_app;
GRANT SELECT, INSERT, UPDATE (building) ON place TO nameplate_app;
GRANT SELECT, INSERT ON event_outbox TO nameplate_app;
GRANT SELECT, INSERT ON import TO nameplate_app;
GRANT SELECT, INSERT, UPDATE ON erp_claim TO nameplate_app;
GRANT SELECT, UPDATE ON webhook_delivery TO nameplate_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON plan TO nameplate_app;
GRANT SELECT, INSERT ON plan_visit, plan_member TO nameplate_app;
GRANT USAGE ON SEQUENCE plan_number TO nameplate_app;
GRANT SELECT, INSERT ON work_request, work_line, work_event TO nameplate_app;
-- imsys's state is replaced, not history.
GRANT SELECT, INSERT, UPDATE, DELETE ON gateway_state, gateway_meter TO nameplate_app;
GRANT UPDATE (state, state_at, attempts, next_attempt, last_error, reason, work_order, sent_at, cancel_by_hand)
    ON work_request TO nameplate_app;
GRANT UPDATE (state, done_on, notes, noted_at, settled_at, settled_by) ON work_line TO nameplate_app;
-- A commit analyses the plan tables at once (MAINTAIN: VACUUM, ANALYZE, REINDEX; never a change of rows).
GRANT MAINTAIN ON plan, plan_visit, plan_member, work_request, work_line TO nameplate_app;
-- Statistics after a bulk load (`seed`): MAINTAIN lets it ANALYZE, and changes no row.
-- Without it ANALYZE skips every table and the planner guesses on an empty one.
GRANT MAINTAIN ON ALL TABLES IN SCHEMA public TO nameplate_app;
