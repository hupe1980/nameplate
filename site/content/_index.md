+++
title = "nameplate"
description = "Eichfrist (verification period) of German electricity, gas, water and heat meters under MessEV § 34 and Annex 7, every provision quoted. Calculator, register, API, MCP."

[extra]
features = [
  "Eichfrist (verification period) under MessEV § 34 and Annex 7, quoting every provision",
  "Sampling plan under GM-VA SPV with the latest safe test start",
  "Lots from the register: countdown to the test start, lot file, decision",
  "Register of the meter estate with as-of date and as-known date",
  "Plans for meter exchange: visits per month, one visit per building",
  "Work requests to the field service (TMF697), outcomes recorded as removal and installation",
  "ERP import: CSV and SAP IS-U, preview, commit as one change set",
  "Fourteen checks (Befunde) over the estate and the smart meter gateways, each with its rule and first action",
  "Smart meter gateway operation from imsys: certificate, last contact, meters heard",
  "Container image for amd64 and arm64 with SBOM, provenance and Sigstore attestation",
  "AI proposals, checked and labelled: a question as a query, a nameplate from a photo",
  "Rule watch: every quotation checked weekly against the published statute",
  "REST API, MCP server, webhooks and CloudEvents, sign-in with OAuth 2.0 (RFC 9068)",
]
faq = [
  { q = "What is the Eichfrist of a meter?", a = "The period during which a verified meter may be used for billing in Germany. Its length is set by Annex 7 (Anlage 7) of the Measures and Verification Ordinance (MessEV), its start and end by MessEV § 34. After it, the meter must be re-verified, extended by a sampling test, or replaced." },
  { q = "How long is the verification period of an electricity meter in Germany?", a = "An electronic electricity meter: 8 years (Anlage 7 Nr. 6.3); a Ferraris meter with an induction element: 16 years (Nr. 6.1). Periods of a year or more end only at the end of the calendar year in which they end arithmetically (MessEV § 34 Abs. 2 Satz 1): a meter marked M19 may be used until 31 December 2027." },
  { q = "How long is the verification period of water, gas and heat meters?", a = "Cold and hot water meters 6 years (Anlage 7 Nr. 5.5.1 and 5.5.2), heat meters 6 years (Nr. 7.1), diaphragm gas meters up to 10 m³/h 8 years (Nr. 5.6.2). Smart meter gateways and instrument transformers have no period." },
  { q = "When does the Eichfrist start?", a = "With the verification, with placing on the market, or, when only the marking is known, with the year on the nameplate: a meter marked M19 is presumed placed on the market in 2019 (MessEV § 34 Abs. 1 and Abs. 2 Satz 2). After a timely re-verification the new period starts when the old one ends (§ 34 Abs. 3)." },
  { q = "What is the sampling procedure (Stichprobenverfahren)?", a = "A lot of identical meters can extend its verification period if a sample passes the test. Plan, size and acceptance numbers are set by GM-VA SPV. nameplate computes whether a lot can be saved, with which plan, and the latest day the test must start so that the exchange still succeeds if it fails. The register forms the lots itself and writes the lot file for the test body." },
  { q = "How large may the estate be?", a = "Measured with 1.1 million devices on a laptop: a device page in 4 ms, the first page of all devices in 29 ms, the Fristenhorizont in 145 ms. Re-deriving every period after a rule change takes 29 seconds." },
  { q = "How do I plan the meter exchange?", a = "With a plan: a query such as frist:2027 sparte:gas and how many visits your team manages per month. nameplate bundles every device of a building, across utilities, into one visit, spreads the visits over the months by due date and shows every device that would come after its period. For a smart meter rollout it keeps the three-month notice of MsbG § 37 Abs. 2." },
  { q = "How do the work requests reach the field service?", a = "On commit, each visit becomes a work request in the open contract work-request@1 (TMF697): device, nameplate, time window, what to install. nameplate sends it to your field service system, or only shows it while no receiver is set. The outcome comes back signed; removal, receipt and installation of the new meter are then in the register, with the new period. Whatever does not fit is checked by a person." },
  { q = "Can I see whether my smart meter gateways are running?", a = "Yes, if your gateway administrator uses imsys or speaks its contract: imsys reports every state signed, nameplate keeps it beside the register. An expired TLS certificate (BSI TR-03109-4), a gateway silent for 14 days, a gateway the register does not know, and a meter a gateway hears far from where it is installed become findings." },
  { q = "Is nameplate available as a container?", a = "Yes: ghcr.io/hupe1980/nameplate-nameplated for amd64 and arm64, distroless and non-root, with an SBOM, SLSA provenance and a Sigstore attestation that gh attestation verify checks. just demo runs it beside the field service system fieldlink." },
  { q = "Does nameplate replace the verification authority?", a = "No. nameplate computes what MessEG, MessEV and GM-VA SPV require and shows every step with the wording of the law. The Eichbehörde decides." },
  { q = "Is my data uploaded?", a = "No. The calculator runs as WebAssembly in your browser and sends nothing. You run the register yourself, with your own PostgreSQL database." },
  { q = "What about meters in stock and devices without verification duty?", a = "The period keeps running in stock. When it has run out, nameplate reports the finding „Im Lager, Eichfrist abgelaufen“: re-verify before installing, or retire. Control boxes, CLS modems and ripple control receivers are recorded as a type without verification duty; they have a place, a building and plans, but no period." },
  { q = "What does nameplate do with AI?", a = "Only proposals, and only when you configure a model: a question becomes a query, an unfamiliar ERP export gets a profile, a type without a basis gets an Annex 7 row, a nameplate photo is compared with the register field by field. nameplate checks every proposal and you accept it; a model never computes a period. nameplate measures a model against fixed eval sets. Without a model nothing is missing except the proposals." },
  { q = "Can I run the register on a network?", a = "Yes, with sign-in through your identity provider (Keycloak, Entra ID, Auth0 …): nameplate checks access tokens under RFC 9068, with one scope to read and one to write. Without sign-in it listens on its own machine only." },
  { q = "Can an AI assistant query the verification periods?", a = "Yes. The register speaks the Model Context Protocol (MCP): an assistant can read findings, devices by query, places, plans, work requests, lots, gateways and the horizon, with the same derivation as the desk. It cannot write." },
]
+++
