//! `/api/v1/proposals`: a model proposes, a judge says whether it is any good, a person
//! commits. Without `NAMEPLATE_MODEL` every endpoint but the first answers
//! 501 `model-unconfigured`. Every endpoint is loopback only with a non-simple content
//! type, like the writes: a model call costs the operator money. None of them records
//! anything except the two `…/confirm`, which record one `corrected` fact a person asked for.

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use nameplate_core::proposal::{self, Check, DISCLOSURE, ProfileVerdict, RowVerdict};
use nameplate_core::register::frist::frist_of;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{Answer, Api, Problem, Shared, csv_body, import_profile, json_body, loopback_host, problem};
use crate::confirm::{with_plate, with_row};
use crate::model::{Failure, Image, MAX_IMAGE, Model};
use crate::proposals::{self as ask, BauartAnswer, BauartInput, Refused};

// ── Answers ──────────────────────────────────────────────────────────────────

/// What the configured model can do.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Capabilities {
    /// `<provider>:<model>`; null without a model: the desk then shows no AI affordance.
    #[schema(example = "anthropic:claude-sonnet-5-5")]
    pub model: Option<String>,
    /// The operator declared the model a processor: it may see photos and whole rows.
    pub processor: bool,
    /// The kinds of proposal it makes: `query`, `profile`, `bauart`, and `plate` for a processor.
    pub kinds: Vec<&'static str>,
}

/// The marking every proposal carries (Art. 50 KI-Verordnung).
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Generated {
    /// The model that made it.
    #[schema(example = "anthropic:claude-sonnet-5-5")]
    pub model: String,
    /// The disclosure, in German.
    pub disclosure: &'static str,
    /// The source a fact from it carries, before `:<handle>`.
    #[schema(example = "ki:bauart:claude-sonnet-5-5")]
    pub source: String,
}

fn generated(model: &Model, kind: &str) -> Generated {
    Generated { model: model.name(), disclosure: DISCLOSURE, source: model.source(kind) }
}

/// A question as a query.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct QueryProposal {
    /// The question.
    pub question: String,
    /// The query, as the parser writes it.
    #[schema(example = "sparte:gas frist:2027")]
    pub query: String,
    /// Each term in German, as the device list shows it.
    pub terms: Vec<String>,
    /// The marking.
    pub generated: Generated,
}

/// One refusal group explained.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Explanation {
    /// The file's column.
    pub column: String,
    /// The refused value.
    pub value: String,
    /// Why, in German.
    pub text: String,
}

/// A row the proposal reads worse.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct WorseLine {
    /// The file's line.
    pub line: u32,
    /// What changed.
    pub what: String,
}

/// The judge's finding on a profile: the whole file read with both.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ProfileJudgement {
    /// `better`, `same`, `worse` or `invalid`.
    #[schema(example = "better")]
    pub verdict: &'static str,
    /// Data rows.
    pub rows: usize,
    /// Refused by the current profile.
    pub refused_before: usize,
    /// Refused by the proposal.
    pub refused_after: usize,
    /// Rows read worse, at most 20.
    pub worse: Vec<WorseLine>,
    /// Rows read worse in all.
    pub worse_count: usize,
    /// Why the proposal is invalid.
    pub invalid: Option<String>,
}

/// A proposed profile.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct ProfileProposal {
    /// The profile (`nameplate.profile/1`) to review, save in the profile folder and use.
    pub toml: String,
    /// The current refusals explained.
    pub explanations: Vec<Explanation>,
    /// The judge's finding.
    pub judgement: ProfileJudgement,
    /// The marking.
    pub generated: Generated,
}

/// A proposed Anlage 7 row, exemption or question for a Bauart.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct BauartProposal {
    /// The Bauart.
    pub bauart: Uuid,
    /// Its manufacturer and type.
    pub flag: String,
    /// Its type designation.
    pub designation: String,
    /// The proposed row.
    #[schema(example = "6.1")]
    pub row: Option<String>,
    /// The row's name in Anlage 7.
    pub row_name: Option<&'static str>,
    /// No measuring instrument, because …
    pub exempt: Option<String>,
    /// A question for the planner instead of a guess.
    pub question: Option<String>,
    /// Why, in German.
    pub reason: String,
    /// `fits`, `contradicts`, `unknown` or `not-a-row`; null for a question.
    #[schema(example = "fits")]
    pub verdict: Option<&'static str>,
    /// The judge's reason.
    pub verdict_text: Option<String>,
    /// The marking.
    pub generated: Generated,
}

/// One plate field against the register.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlateField {
    /// `flag`, `designation`, `serial`, `marking`, `approval`, `din`.
    pub field: &'static str,
    /// In German.
    pub label: &'static str,
    /// As read; null when the model was not sure.
    pub read: Option<String>,
    /// As recorded.
    pub recorded: Option<String>,
    /// `equal`, `differs`, `unread` or `inconsistent`.
    #[schema(example = "differs")]
    pub check: &'static str,
    /// Why inconsistent.
    pub note: Option<String>,
}

/// The Fristende the register gives, and the one the plate's marking would give.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Fristenden {
    /// As recorded.
    pub register: Option<String>,
    /// With the marking read.
    pub plate: Option<String>,
}

/// A plate read and compared with the register.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct PlateProposal {
    /// The device.
    pub device: Uuid,
    /// Every field compared.
    pub fields: Vec<PlateField>,
    /// When the marking differs: both Fristenden.
    pub fristende: Option<Fristenden>,
    /// The marking.
    pub generated: Generated,
}

/// A confirmed correction.
#[derive(Debug, Serialize, ToSchema, JsonSchema)]
pub struct Confirmed {
    /// The `corrected` fact.
    pub fact: Uuid,
    /// Its source.
    #[schema(example = "ki:bauart:claude-sonnet-5-5:mk")]
    pub source: String,
}

// ── Requests ─────────────────────────────────────────────────────────────────

/// A question.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
pub struct QuestionInput {
    /// 1–500 characters.
    #[schema(example = "Gaszähler, die 2027 ablaufen")]
    pub question: String,
}

/// A Bauart to propose a row for.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
pub struct BauartInputBody {
    /// The Bauart's id.
    pub bauart: Uuid,
}

/// A confirmed row or exemption.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
pub struct BauartConfirm {
    /// The Bauart.
    pub bauart: Uuid,
    /// The row; or
    pub row: Option<String>,
    /// why it is no measuring instrument.
    pub exempt: Option<String>,
    /// Who confirms: a handle of 1–16 characters.
    #[schema(example = "mk")]
    pub by: String,
}

/// A confirmed plate reading.
#[derive(Debug, Deserialize, ToSchema, JsonSchema)]
pub struct PlateConfirm {
    /// The device.
    pub device: Uuid,
    /// The marking as read; or
    pub marking: Option<String>,
    /// the serial as read.
    pub serial: Option<String>,
    /// Who confirms: a handle of 1–16 characters.
    #[schema(example = "mk")]
    pub by: String,
}

/// Which profile the export is read with now.
#[derive(Debug, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct ProfileParams {
    /// A profile's name from `GET /api/v1/profiles` (default `standard`).
    #[param(example = "sap-isu")]
    pub profile: Option<String>,
}

/// Which device the photo shows.
#[derive(Debug, Deserialize, IntoParams, JsonSchema)]
#[into_params(parameter_in = Query)]
pub struct PlateParams {
    /// Any identity of the device.
    #[param(example = "1EMH0012345678")]
    pub device: String,
}

// ── Guards ───────────────────────────────────────────────────────────────────

fn model(api: &Api) -> Answer<&Model> {
    api.model.as_deref().ok_or_else(|| {
        problem(
            StatusCode::NOT_IMPLEMENTED,
            "model-unconfigured",
            "Kein Modell eingerichtet (NAMEPLATE_MODEL). nameplate arbeitet ohne; Vorschläge gibt es erst mit einem.",
        )
    })
}

fn local(headers: &HeaderMap) -> Answer<()> {
    if loopback_host(headers) {
        Ok(())
    } else {
        Err(problem(
            StatusCode::FORBIDDEN,
            "host-refused",
            "Ohne Anmeldung mache ich Vorschläge nur über diese Maschine.",
        ))
    }
}

async fn json<T: serde::de::DeserializeOwned>(headers: &HeaderMap, body: Body) -> Answer<T> {
    local(headers)?;
    if !json_body(headers) {
        return Err(problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "media-type-unsupported",
            "Schick die Anfrage als application/json.",
        ));
    }
    let bytes = axum::body::to_bytes(body, 16 * 1024).await.map_err(|_| {
        problem(StatusCode::PAYLOAD_TOO_LARGE, "request-too-large", "Höchstens 16 KiB je Anfrage.")
    })?;
    serde_json::from_slice(&bytes).map_err(|e| {
        problem(StatusCode::BAD_REQUEST, "body-malformed", &format!("Die Anfrage ist so nicht lesbar: {e}."))
    })
}

fn failed(r: Refused) -> Problem {
    match r {
        Refused::Model(f) => model_failed(&f),
        Refused::Unanswered(e) => Problem::refused(
            "question-unanswered",
            format!(
                "Aus der Frage wurde keine Abfrage, die nameplate lesen kann ({e}). Formulier sie anders oder schreib die Abfrage selbst."
            ),
        ),
        Refused::Input(r) => Problem::refused(r.code, r.message),
    }
}

fn model_failed(f: &Failure) -> Problem {
    let (status, code, text) = f.problem();
    Problem::new(StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY), code, text)
}

fn answer<T: Serialize>(status: StatusCode, r: Answer<T>) -> Response {
    match r {
        Ok(v) => (status, axum::Json(v)).into_response(),
        Err(p) => p.into_response(),
    }
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// What the configured model can do; the desk shows exactly these affordances.
#[utoipa::path(get, path = "/api/v1/proposals", operation_id = "getProposals", tag = "proposals",
    responses((status = 200, description = "The model, if one is configured", body = Capabilities)))]
pub(super) async fn capabilities(State(api): State<Shared>) -> axum::Json<Capabilities> {
    let (model, processor) = api.model.as_deref().map_or((None, false), |m| (Some(m.name()), m.processor));
    let kinds = match (&model, processor) {
        (None, _) => vec![],
        (Some(_), false) => vec!["query", "profile", "bauart"],
        (Some(_), true) => vec!["query", "profile", "bauart", "plate"],
    };
    axum::Json(Capabilities { model, processor, kinds })
}

/// Fragen: a question in German as a query the parser reads, with one retry carrying the
/// parser's refusal. The answer is the query; the register answers it.
#[utoipa::path(post, path = "/api/v1/proposals/query", operation_id = "proposeQuery", tag = "proposals",
    request_body = QuestionInput,
    responses(
        (status = 200, description = "The query, judged by the parser", body = QueryProposal),
        (status = 403, description = "Not this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Not `application/json`", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "The question is empty, too long or has control characters (`question-invalid`); no readable query came of it (`question-unanswered`)", body = Problem, content_type = "application/problem+json"),
        (status = 501, description = "No model (`model-unconfigured`)", body = Problem, content_type = "application/problem+json"),
        (status = 502, description = "The model's answer was unusable (`model-answer-invalid`, `model-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Four proposals running (`model-busy`)", body = Problem, content_type = "application/problem+json"),
        (status = 504, description = "No answer in 60 s (`model-timeout`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn query(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    answer(
        StatusCode::OK,
        async {
            let m = model(&api)?;
            let input: QuestionInput = json(&headers, body).await?;
            let q = proposal::question(&input.question)
                .map_err(|r| Problem::refused(r.code, r.message).on(r.field))?;
            let (text, parsed) = ask::query(m, q, api.today()).await.map_err(failed)?;
            Ok(QueryProposal {
                question: q.to_owned(),
                query: text,
                terms: parsed.terms.iter().map(nameplate_core::query::Term::label).collect(),
                generated: generated(m, "fragen"),
            })
        }
        .await,
    )
}

/// Abgleich: a profile proposed for an export the current profile reads badly, judged by
/// reading the whole file with both. The model sees the header, value shapes and the
/// values of device-type columns, whole rows only when it is a processor.
#[utoipa::path(post, path = "/api/v1/proposals/profile", operation_id = "proposeProfile", tag = "proposals",
    params(ProfileParams),
    request_body(content = String, content_type = "text/csv"),
    responses(
        (status = 200, description = "The profile and the judge's finding", body = ProfileProposal),
        (status = 403, description = "Not this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "More than 64 MiB", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Not `text/csv`", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Unknown profile or unreadable file", body = Problem, content_type = "application/problem+json"),
        (status = 501, description = "No model (`model-unconfigured`)", body = Problem, content_type = "application/problem+json"),
        (status = 502, description = "The model's answer was unusable", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Four proposals running (`model-busy`)", body = Problem, content_type = "application/problem+json"),
        (status = 504, description = "No answer in 60 s (`model-timeout`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn profile(
    State(api): State<Shared>,
    Query(q): Query<ProfileParams>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let m = match model(&api) {
        Ok(m) => m,
        Err(p) => return p.into_response(),
    };
    let bytes = match csv_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let current = match import_profile(&api, q.profile.as_deref()) {
        Ok(p) => p,
        Err(r) => return r,
    };
    answer(
        StatusCode::OK,
        async {
            let p = ask::profile(m, &current, &bytes).await.map_err(failed)?;
            let j = p.judgement;
            Ok(ProfileProposal {
                toml: p.toml,
                explanations: p
                    .explanations
                    .into_iter()
                    .map(|e| Explanation { column: e.column, value: e.value, text: e.text })
                    .collect(),
                judgement: ProfileJudgement {
                    verdict: match j.verdict {
                        ProfileVerdict::Better => "better",
                        ProfileVerdict::Same => "same",
                        ProfileVerdict::Worse => "worse",
                        ProfileVerdict::Invalid => "invalid",
                    },
                    rows: j.rows,
                    refused_before: j.refused_before,
                    refused_after: j.refused_after,
                    worse: j.worse.into_iter().map(|w| WorseLine { line: w.line, what: w.what }).collect(),
                    worse_count: j.worse_count,
                    invalid: j.refusal.map(|r| r.message),
                },
                generated: generated(m, "profil"),
            })
        }
        .await,
    )
}

fn verdict_word(v: RowVerdict) -> &'static str {
    match v {
        RowVerdict::Fits => "fits",
        RowVerdict::Contradicts => "contradicts",
        RowVerdict::Unknown => "unknown",
        RowVerdict::NotARow => "not-a-row",
    }
}

/// Bauart: an Anlage 7 row (or why it is no measuring instrument, or a question) for a
/// Bauart, judged against the medium its devices' DIN numbers name.
#[utoipa::path(post, path = "/api/v1/proposals/bauart", operation_id = "proposeBauart", tag = "proposals",
    request_body = BauartInputBody,
    responses(
        (status = 200, description = "The proposal and the judge's finding", body = BauartProposal),
        (status = 403, description = "Not this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such Bauart (`bauart-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 501, description = "No model (`model-unconfigured`)", body = Problem, content_type = "application/problem+json"),
        (status = 502, description = "The model's answer was unusable", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn bauart(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    answer(
        StatusCode::OK,
        async {
            let m = model(&api)?;
            let input: BauartInputBody = json(&headers, body).await?;
            let b = api
                .store
                .bauart_facts(input.bauart)
                .await
                .map_err(|e| super::failed(&e))?
                .ok_or_else(|| Problem::not_found("bauart-unknown", "Diese Bauart kenne ich nicht."))?;
            let nameplate_core::register::Content::BauartRecorded { flag, designation, approval, .. } =
                &b.content
            else {
                return Err(Problem::not_found("bauart-unknown", "Diese Bauart kenne ich nicht."));
            };
            let p = ask::bauart(
                m,
                &BauartInput {
                    flag: flag.clone(),
                    designation: designation.clone(),
                    approval: approval.clone(),
                    dins: b.dins.clone(),
                    devices: b.devices,
                },
            )
            .await
            .map_err(failed)?;
            let (row, exempt, question) = match p.answer {
                BauartAnswer::Row(r) => (Some(r), None, None),
                BauartAnswer::Exempt(e) => (None, Some(e), None),
                BauartAnswer::Question(q) => (None, None, Some(q)),
            };
            Ok(BauartProposal {
                bauart: input.bauart,
                flag: flag.clone(),
                designation: designation.clone(),
                row,
                row_name: p.judgement.as_ref().and_then(|j| j.name),
                exempt,
                question,
                reason: p.reason,
                verdict: p.judgement.as_ref().map(|j| verdict_word(j.verdict)),
                verdict_text: p.judgement.map(|j| j.message),
                generated: generated(m, "bauart"),
            })
        }
        .await,
    )
}

fn sign(by: &str) -> Answer<String> {
    nameplate_core::plan::sign(by).map_err(|e| Problem::refused(e.code, e.message).on(e.field))
}

/// Record a confirmed row or exemption: a `corrected` fact of the Bauart's
/// `bauart-recorded`, source `ki:bauart:<model>:<handle>`. Every device of the Bauart
/// gets its Frist from the rule.
#[utoipa::path(post, path = "/api/v1/proposals/bauart/confirm", operation_id = "confirmBauart", tag = "proposals",
    request_body = BauartConfirm,
    responses(
        (status = 201, description = "Recorded", body = Confirmed),
        (status = 403, description = "Not this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such Bauart (`bauart-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Neither or both of row and exempt, an unknown row, or a bad handle", body = Problem, content_type = "application/problem+json"),
        (status = 501, description = "No model (`model-unconfigured`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn confirm_bauart(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    answer(
        StatusCode::CREATED,
        async {
            let m = model(&api)?;
            let c: BauartConfirm = json(&headers, body).await?;
            let by = sign(&c.by)?;
            let row = c.row.as_deref().map(str::trim).filter(|r| !r.is_empty());
            let exempt = c.exempt.as_deref().map(|e| proposal::clean(e, 200)).filter(|e| !e.is_empty());
            match (row, &exempt) {
                (Some(r), None) if nameplate_core::eichfrist::row(r).is_some() => {}
                (None, Some(_)) => {}
                (Some(_), None) => {
                    return Err(Problem::refused("row-unknown", "Diese Zeile der Anlage 7 kenne ich nicht.")
                        .on("row"));
                }
                _ => {
                    return Err(Problem::refused(
                        "confirm-invalid",
                        "Bestätige genau eines: eine Zeile oder warum die Bauart nicht eichpflichtig ist.",
                    ));
                }
            }
            let b = api
                .store
                .bauart_facts(c.bauart)
                .await
                .map_err(|e| super::failed(&e))?
                .ok_or_else(|| Problem::not_found("bauart-unknown", "Diese Bauart kenne ich nicht."))?;
            let replacement = with_row(&b.content, row, exempt.as_deref())
                .map_err(|r| Problem::refused(r.code, r.message))?;
            let source = format!("{}:{by}", m.source("bauart"));
            let fact =
                api.store.correct(b.original, replacement, &source).await.map_err(|e| super::failed(&e))?;
            Ok(Confirmed { fact, source })
        }
        .await,
    )
}

fn image_type(headers: &HeaderMap) -> Option<&'static str> {
    let m = headers.get(header::CONTENT_TYPE)?.to_str().ok()?.split(';').next()?.trim().to_ascii_lowercase();
    ["image/jpeg", "image/png", "image/webp"].into_iter().find(|t| *t == m)
}

/// Typenschild: a photo of a device's plate read by the model and compared field by field
/// with the register. Only for a processor: a photo can show more than the plate.
#[utoipa::path(post, path = "/api/v1/proposals/plate", operation_id = "proposePlate", tag = "proposals",
    params(PlateParams),
    request_body(content = Vec<u8>, content_type = "image/jpeg"),
    responses(
        (status = 200, description = "The reading against the register", body = PlateProposal),
        (status = 403, description = "Not this machine (`host-refused`), or the model is no processor (`processor-required`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such device (`device-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "More than 8 MiB (`request-too-large`)", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Not JPEG, PNG or WebP (`media-type-unsupported`)", body = Problem, content_type = "application/problem+json"),
        (status = 501, description = "No model (`model-unconfigured`)", body = Problem, content_type = "application/problem+json"),
        (status = 502, description = "The model's answer was unusable", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn plate(
    State(api): State<Shared>,
    Query(q): Query<PlateParams>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    answer(StatusCode::OK, async {
        let m = model(&api)?;
        local(&headers)?;
        if !m.processor {
            return Err(problem(
                StatusCode::FORBIDDEN,
                "processor-required",
                "Fotos gehen nur an ein Modell, das als Auftragsverarbeiter erklärt ist (NAMEPLATE_MODEL_PROCESSOR): ein Foto kann mehr zeigen als das Schild.",
            ));
        }
        let media_type = image_type(&headers).ok_or_else(|| {
            problem(StatusCode::UNSUPPORTED_MEDIA_TYPE, "media-type-unsupported", "Schick das Foto als JPEG, PNG oder WebP.")
        })?;
        let too_large = || problem(StatusCode::PAYLOAD_TOO_LARGE, "request-too-large", "Höchstens 8 MiB je Foto.");
        let length = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
        if length.is_some_and(|n| n > MAX_IMAGE) {
            return Err(too_large());
        }
        // The device first: no photo is read for a device nameplate does not know.
        let id = api
            .store
            .find(&q.device)
            .await
            .map_err(|e| super::failed(&e))?
            .ok_or_else(|| Problem::not_found("device-unknown", "Dieses Gerät kenne ich nicht."))?;
        let view = api
            .store
            .device(id, None)
            .await
            .map_err(|e| super::failed(&e))?
            .ok_or_else(|| Problem::not_found("device-unknown", "Dieses Gerät kenne ich nicht."))?;
        let bytes = axum::body::to_bytes(body, MAX_IMAGE).await.map_err(|_| too_large())?;
        let read = ask::plate(m, &Image { media_type, bytes: bytes.to_vec() }).await.map_err(failed)?;
        let ident = &view.device.identity;
        let recorded = proposal::Plate {
            flag: Some(view.bauart.flag.as_str().to_owned()),
            designation: Some(view.bauart.designation.clone()),
            serial: Some(ident.serial.clone()),
            marking: ident.marking.clone(),
            approval: view.bauart.approval.clone(),
            din: ident.din.clone(),
        };
        let checks = proposal::plate(&read, &recorded);
        let marking = checks.iter().find(|c| c.field == "marking" && c.check == Check::Differs);
        let fristende = marking.and_then(|c| c.read.as_deref()).map(|read| {
            let mut other = view.device.clone();
            other.identity.marking = Some(marking_key(read));
            let end = |d: &nameplate_core::register::device::Device| {
                frist_of(d, &view.bauart).ok().and_then(|f| f.eichfrist).and_then(|e| e.last_day).map(|d| d.to_string())
            };
            Fristenden { register: end(&view.device), plate: end(&other) }
        });
        Ok(PlateProposal {
            device: id,
            fields: checks
                .into_iter()
                .map(|c| PlateField {
                    field: c.field,
                    label: c.label,
                    read: c.read,
                    recorded: c.recorded,
                    check: match c.check {
                        Check::Equal => "equal",
                        Check::Differs => "differs",
                        Check::Unread => "unread",
                        Check::Inconsistent => "inconsistent",
                    },
                    note: c.note,
                })
                .collect(),
            fristende,
            generated: generated(m, "typenschild"),
        })
    }.await)
}

/// „M 17", „m17" → „M17".
fn marking_key(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase()
}

/// Record a confirmed plate reading: a `corrected` fact of the device's
/// `device-received` with the marking or serial read, source `ki:typenschild:<model>:<handle>`.
#[utoipa::path(post, path = "/api/v1/proposals/plate/confirm", operation_id = "confirmPlate", tag = "proposals",
    request_body = PlateConfirm,
    responses(
        (status = 201, description = "Recorded", body = Confirmed),
        (status = 403, description = "Not this machine (`host-refused`)", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such device (`device-unknown`)", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Nothing to correct, a marking that is none, or a bad handle", body = Problem, content_type = "application/problem+json"),
        (status = 501, description = "No model (`model-unconfigured`)", body = Problem, content_type = "application/problem+json")))]
pub(super) async fn confirm_plate(State(api): State<Shared>, headers: HeaderMap, body: Body) -> Response {
    answer(
        StatusCode::CREATED,
        async {
            let m = model(&api)?;
            let c: PlateConfirm = json(&headers, body).await?;
            let by = sign(&c.by)?;
            let marking = c.marking.as_deref().map(marking_key).filter(|s| !s.is_empty());
            let serial = c.serial.as_deref().map(|s| proposal::clean(s, 64)).filter(|s| !s.is_empty());
            if marking.is_none() && serial.is_none() {
                return Err(Problem::refused(
                    "confirm-invalid",
                    "Bestätige die Kennzeichnung oder die Seriennummer.",
                ));
            }
            let (original, content) = api
                .store
                .receipt(c.device)
                .await
                .map_err(|e| super::failed(&e))?
                .ok_or_else(|| Problem::not_found("device-unknown", "Dieses Gerät kenne ich nicht."))?;
            let replacement = with_plate(&content, marking.as_deref(), serial.as_deref())
                .map_err(|r| Problem::refused(r.code, r.message))?;
            let source = format!("{}:{by}", m.source("typenschild"));
            let fact =
                api.store.correct(original, replacement, &source).await.map_err(|e| super::failed(&e))?;
            Ok(Confirmed { fact, source })
        }
        .await,
    )
}
