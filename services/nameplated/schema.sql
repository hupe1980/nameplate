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
    CHECK ((melo IS NULL) <> (site IS NULL))
);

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
    reason         text,
    derivation     jsonb,
    -- Copied from the device, so that the horizon counts one index and joins nothing.
    bauart_id      uuid NOT NULL REFERENCES bauart (id),
    on_books       boolean NOT NULL
);
CREATE INDEX frist_due ON frist (due, device_id);
CREATE INDEX frist_horizon ON frist (bauart_id, due) WHERE on_books;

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

-- The runtime role: history (facts, events) is insert-only, installations may only be
-- closed, the webhook cursor only moves forward.
GRANT USAGE ON SCHEMA public TO nameplate_app;
GRANT SELECT, UPDATE ON clock TO nameplate_app;
GRANT SELECT, INSERT ON fact TO nameplate_app;
GRANT SELECT, INSERT, UPDATE ON installation TO nameplate_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON bauart, device, external_id, frist TO nameplate_app;
GRANT SELECT, INSERT ON place TO nameplate_app;
GRANT SELECT, INSERT ON event_outbox TO nameplate_app;
GRANT SELECT, UPDATE ON webhook_delivery TO nameplate_app;
-- Statistics after a bulk load (`seed`): MAINTAIN lets it ANALYZE, and changes no row.
-- Without it ANALYZE skips every table and the planner guesses on an empty one.
GRANT MAINTAIN ON ALL TABLES IN SCHEMA public TO nameplate_app;
