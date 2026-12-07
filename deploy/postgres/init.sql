-- The runtime role. It owns nothing: schema.sql grants it exactly what nameplated needs
-- (002-register/SR-001). Development password only; production sets its own.
CREATE ROLE nameplate_app LOGIN PASSWORD 'nameplate_app';
