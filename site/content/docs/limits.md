+++
title = "Status and limits"
description = "Where nameplate stands and what it does not do: no decisions in place of the verification authority, no roles, periods only for utility meters."
weight = 120

[extra]
group = "Operate"
+++

This page states how stable nameplate is and what it deliberately leaves out.

## Status
**Experimental, before 1.0.** The contracts `nameplate.rule/1` and `nameplate.fact/1`, the API
`/api/v1` and the database schema may change until then, without migration; every such change
is listed in the [CHANGELOG](https://github.com/hupe1980/nameplate/blob/main/CHANGELOG.md).

## Limits
- **No decisions.** nameplate computes what MessEG, MessEV and GM-VA SPV prescribe. Whether a
  period is extended is decided by the *Eichbehörde* (verification authority, see the
  [glossary](@/docs/glossary.md#eichbehoerde)).
- **Read or write, no finer rights.** [Sign-in](@/docs/sign-in.md) knows two scopes.
  Whoever may write may write everything; there are no roles per *Sparte* (utility) or grid
  area.
- **Work requests without cancellation.** The contract `work-request@1` has no cancellation
  yet: a sent [Auftrag](@/docs/work-requests.md) (work request) of a withdrawn plan is
  cancelled by a person at the field service.
- **Gateways only as imsys reports them.** nameplate keeps the latest state per
  [gateway](@/docs/gateways.md), no history, and talks to no gateway itself.
- **Homogeneity as far as the register knows it.** A [lot](@/docs/lots.md) groups devices of
  the same *Bauart*, the same end of period and the same previous extension. Revision,
  measuring range, error limits and software version are not in the register: you check those
  yourself.
- **Periods only for utility meters.** Anlage 7 Nr. 5.5.1 to 10.3: water, gas, electricity,
  heat. The register keeps the smart meter gateway (Nr. 6.8, no period) without a period, and
  control boxes, CLS modules and routers as
  [not subject to verification](@/docs/register.md#not-subject-to-verification): with location and
  history. Scales, fuel dispensers and other rows are not covered.
- **AI only proposes.** A [model](@/docs/ai.md) decides nothing and writes nothing:
  nameplate checks every proposal, a person accepts it. Without a model nothing is missing
  except the proposals.
- **No persons.** A fact has no field for names or addresses; a location is a MeLo ID (metering
  location, see the [glossary](@/docs/glossary.md#melo)) or a key of your own.
