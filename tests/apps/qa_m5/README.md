# qa_m5

A test app, not for production. It defines "M5 Order" (submittable, named by its title, a Link
to User, a child table "M5 Order Item") with every controller hook and a `doc_events` hook for
each event, all recording into `qa_m5.trace.EVENTS`. Its controller also overrides five steps
(`check_if_latest`, `run_before_save_methods`, `db_insert`, `submit`, `cancel`); each override
records itself and calls `super()`. `tools/m5-lifecycle` installs it on two
stock sites and runs the same scenario under stock Frappe and RFrappe.
