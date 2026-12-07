# Security policy

The register holds where devices are installed, which ties a device to a household, and
receives events and imports from other systems. An import or event accepted that should
be refused, a panic or an unbounded allocation on any input, or a record shown to
someone without the right to see it, is a bug; please report one privately.

The rule (`nameplate.rule/1`) answers requests from anyone: from the command line, from the
browser module, from a service. A panic, an answer that takes unbounded time or memory
(requests are capped at 64 KiB, lots at 150,000 devices), a refusal that echoes control
characters unmasked, or a page of the site that runs code it did not ship, is a bug too.
A wrong date is a bug as well: please include the request.

The register has no sign-in. `nameplated serve` therefore binds loopback addresses only and
refuses any other; whatever exposes it must authenticate. Its writes and its MCP endpoint
refuse a foreign `Host` header and any body that is not `application/json`, so a web page
cannot plant a fact or reach the register through DNS rebinding. The runtime database role
can append facts but never change or delete one. A way around any of this, text from a fact
that the desk renders as markup, or a webhook delivered unsigned or to an address it was not
configured for, is a bug.

## Reporting

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/hupe1980/nameplate/security/advisories/new)
rather than a public issue.

## Supported versions

Until 1.0, only the latest release receives fixes.
