//! The MCP server in process: the handshake, the tool list, and a call whose structured
//! answer is the REST answer and satisfies the tool's declared output schema.
//! No tool writes: a Bescheid is recorded only over the API from this machine. [006-lose/SR-001]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use nameplated::api::{self, Api};
use nameplated::store::Store;
use serde_json::{Value, json};
use tower::ServiceExt as _;

const REVISION: &str = "2025-11-25";

/// POST one JSON-RPC message to `/mcp` and read the answer.
async fn rpc(app: &axum::Router, host: &str, body: &Value) -> (StatusCode, Value) {
    let r = Request::post("/mcp")
        .header(header::HOST, host)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header("mcp-protocol-version", REVISION)
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = app.clone().oneshot(r).await.expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 22).await.expect("body");
    let text = String::from_utf8_lossy(&bytes);
    // JSON, or an event stream whose last `data:` line is the message.
    let message = serde_json::from_str(&text).unwrap_or_else(|_| {
        text.lines()
            .rev()
            .filter_map(|l| l.strip_prefix("data:"))
            .find_map(|d| serde_json::from_str(d.trim()).ok())
            .unwrap_or(Value::Null)
    });
    (status, message)
}

fn call(method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

fn lazy_store() -> Store {
    // Never connects: initialize and tools/list do not touch the register.
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://nobody@127.0.0.1:1/none")
        .expect("lazy pool");
    Store::from_pool(pool)
}

async fn tools(app: &axum::Router) -> Vec<Value> {
    let (status, list) = rpc(app, "127.0.0.1:8080", &call("tools/list", &json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    list["result"]["tools"].as_array().expect("tools").clone()
}

#[tokio::test]
async fn the_handshake_and_the_tools_are_read_only_and_typed() {
    let app = nameplated::mcp::router(Api::new(lazy_store()));
    let init = call(
        "initialize",
        &json!({"protocolVersion": REVISION, "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
    );
    let (status, answer) = rpc(&app, "localhost:8080", &init).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["result"]["protocolVersion"], REVISION);
    assert_eq!(answer["result"]["serverInfo"]["name"], "nameplated");
    assert!(answer["result"]["capabilities"]["tools"].is_object());

    let tools = tools(&app).await;
    let mut names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "device",
            "find_devices",
            "get_lot",
            "get_plan",
            "horizon",
            "list_findings",
            "list_gateways",
            "list_lots",
            "list_plans",
            "place",
            "plan_work",
            "search",
            "work_request"
        ]
    );
    for t in &tools {
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{}", t["name"]);
        assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        assert_eq!(t["outputSchema"]["type"], "object", "{}", t["name"]);
        jsonschema::validator_for(&t["outputSchema"]).unwrap_or_else(|e| panic!("{}: {e}", t["name"]));
    }

    // A name rebound to this machine is refused (DNS rebinding).
    let (status, _) = rpc(&app, "evil.example", &init).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_tool_answers_what_rest_answers_in_its_declared_shape() {
    let db = db_or_skip!();
    let facts = nameplate_core::register::parse_batch(
        r#"[{"id":"00000000-0000-7000-8000-000000000001","recorded_at":"2024-01-02T08:00:00Z","effective":"2024-01-02","source":"test","kind":"bauart-recorded","bauart":"00000000-0000-7000-8000-00000000000b","flag":"EMH","designation":"eHZ","row":"6.3"},
            {"id":"00000000-0000-7000-8000-000000000002","recorded_at":"2024-01-02T08:01:00Z","effective":"2024-01-02","source":"test","kind":"device-received","device":"00000000-0000-7000-8000-0000000000a1","bauart":"00000000-0000-7000-8000-00000000000b","serial":"12345678","number":"Z-1","marking":"M19"}]"#,
    )
    .expect("facts");
    db.store.record(&facts).await.map_err(|(_, e)| e.to_string()).expect("recorded");
    let draft = db
        .store
        .save_plan(
            None,
            nameplate_core::plan::PlanSettings {
                title: "Strom 2027".into(),
                reason: nameplate_core::plan::Reason::Turnuswechsel,
                scope: "hersteller:EMH".into(),
                start: nameplate_core::plan::Month::parse("2026-12").unwrap(),
                capacity: 10,
                compare: None,
                bundle: true,
                target: None,
                notice: None,
            },
        )
        .await
        .expect("draft");
    let plan_path = format!("/api/v1/plans/{}", draft.id);
    let a = Api { today: Some("2026-11-02".parse().unwrap()), ..Api::new(db.store.clone()) };
    let (mcp, rest) = (nameplated::mcp::router(a.clone()), api::router(a));
    let tools = tools(&mcp).await;

    for (tool, args, path) in [
        ("device", json!({"key": "Z-1"}), "/api/v1/devices/Z-1"),
        ("horizon", json!({}), "/api/v1/horizon"),
        (
            "find_devices",
            json!({"q": "hersteller:EMH ist:lager", "limit": 5}),
            "/api/v1/devices?q=hersteller%3AEMH%20ist%3Alager&limit=5",
        ),
        ("list_findings", json!({}), "/api/v1/findings"),
        ("list_gateways", json!({"filter": "unknown"}), "/api/v1/gateways?filter=unknown"),
        ("search", json!({"q": "EMH:12345678"}), "/api/v1/search?q=EMH:12345678"),
        ("list_plans", json!({}), "/api/v1/plans"),
        ("get_plan", json!({"id": draft.id}), plan_path.as_str()),
    ] {
        let (status, answer) =
            rpc(&mcp, "127.0.0.1", &call("tools/call", &json!({"name": tool, "arguments": args}))).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let result = &answer["result"];
        assert_eq!(result["isError"], false, "{tool}: {result}");
        let structured = &result["structuredContent"];

        let schema = &tools.iter().find(|t| t["name"] == tool).expect("declared")["outputSchema"];
        let validator = jsonschema::validator_for(schema).expect("schema");
        let violations: Vec<String> =
            validator.iter_errors(structured).map(|e| format!("{e} at {}", e.instance_path())).collect();
        assert!(violations.is_empty(), "{tool}: {violations:?}");

        let response = rest.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 22).await.unwrap();
        assert_eq!(
            structured,
            &serde_json::from_slice::<Value>(&bytes).unwrap(),
            "{tool} is the twin of {path}"
        );

        let summary = result["content"][0]["text"].as_str().expect("a sentence first");
        assert!(!summary.starts_with('{'), "{tool}: {summary}");
    }

    // A refusal is a tool error naming its code, not a protocol error.
    let (_, answer) =
        rpc(&mcp, "127.0.0.1", &call("tools/call", &json!({"name": "device", "arguments": {"key": "nope"}})))
            .await;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert!(
        answer["result"]["content"][0]["text"].as_str().is_some_and(|t| t.starts_with("device-unknown:")),
        "{answer}"
    );
    // A malformed query is a tool error with its position. [004-befunde/SR-001]
    let (_, answer) = rpc(
        &mcp,
        "127.0.0.1",
        &call("tools/call", &json!({"name": "find_devices", "arguments": {"q": "frsit:2027"}})),
    )
    .await;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_default();
    assert!(text.starts_with("query-invalid (Stelle 1):") && text.contains("frist"), "{text}");
}
