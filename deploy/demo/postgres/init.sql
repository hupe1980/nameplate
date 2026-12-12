-- Both platforms in one server, each with an owner that applies its schema and a runtime
-- role that owns nothing. Demo passwords: public, never for a deployment.
CREATE ROLE nameplate_owner LOGIN PASSWORD 'nameplate_owner';
CREATE ROLE nameplate_app LOGIN PASSWORD 'nameplate_app';
CREATE DATABASE nameplate OWNER nameplate_owner;
CREATE ROLE fieldlink_owner LOGIN PASSWORD 'fieldlink_owner';
CREATE ROLE fieldlink_app LOGIN PASSWORD 'fieldlink_app' NOSUPERUSER NOCREATEDB NOCREATEROLE;
CREATE DATABASE fieldlink OWNER fieldlink_owner;
