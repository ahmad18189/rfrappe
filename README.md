<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/rfrappe-header-dark.svg">
  <img alt="rfrappe (beta): a Rust framework that runs Frappe apps" src="docs/images/rfrappe-header-light.svg">
</picture>

**RFrappe is a beta project.** It is a rebuild of the Frappe framework in Rust that aims to run
ERPNext, CRM, HRMS and other Frappe apps unmodified, behaving the same way stock Frappe does.

## Status

Beta, and early. Every part is checked against stock Frappe before it counts as done: the same
install, compared table by table and row by row. So far a fresh site's schema and its
first records match stock exactly; see [docs/status.md](docs/status.md) for what works today
and what doesn't yet. Don't run it on a production site.

## Why

Frappe apps keep their Python code. RFrappe takes over the framework underneath them: the
document lifecycle, the database layer, metadata and permissions. The goal is a faster, safer
core without asking app authors to change anything. New apps can also be written fully in Rust.

## Our hope

We built RFrappe as a contribution to the Frappe ecosystem, not a fork that competes with it.
We hope the Frappe team and community find it useful, and that it can one day become part of
Frappe itself. Feedback, issues and reviews from Frappe developers are very welcome.

## Try it

RFrappe is developed in Docker. `docker compose up -d`, then:

```bash
docker compose exec dev cargo test --workspace
```

```bash
docker compose exec dev tools/proto-test
```

The comparisons in `evidence/` read a stock reference bench, installed with
[rbench](https://github.com/ahmad18189/rbench)'s `tools/baseline-install`. The command-line
side, `rbench`, is the Bench replacement that drives RFrappe.

## Not affiliated

RFrappe is an independent project. It is not made, endorsed or supported by Frappe
Technologies. "Frappe", "ERPNext" and their logos are trademarks of Frappe Technologies Pvt.
Ltd. Rust is a trademark of the Rust Foundation.

## License

GPL-3.0-or-later, the same as rbench. See [LICENSE](LICENSE).
