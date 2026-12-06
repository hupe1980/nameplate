# nameplate

The installed base of a utility: which device is installed where, and what is due.

> Experimental: pre-1.0, nothing of the domain is released yet; this release reserves
> the names.

A metering operator may not use a meter past its Eichfrist (MessEG § 37). It has to know
every device it owns, where each is installed, when each must be re-verified or
replaced, which lots a sampling result extends, and which replacement round or smart-meter
rollout wave each belongs to. `nameplate` is that register:

- **the device record** and its installation history at a site or metering location;
- **due dates:** the Eichfrist by MessEV § 34 and Anlage 7, inspections, maintenance;
- **lots and plans:** sampling decisions, a replacement round, a rollout wave;
- **work requests** to the field-service system that does the work, and the device
  change for the system that sends the market messages.

Meters first; charge points and the household's devices (PV, battery, heat pump,
wallbox) next; grid assets only when a grid platform needs them. It is not an ERP: no
asset accounting, purchasing or stock.

## Crates

| Crate | What |
|---|---|
| `nameplate` | the register's domain |
| `nameplate-events` | its CloudEvents catalogue (`de.nameplate.*`); `no_std`, no I/O |
| `nameplate-service` | the service shell, to write a daemon of your own that sits beside the register's |

## Licence

MIT or Apache-2.0, at your option.
