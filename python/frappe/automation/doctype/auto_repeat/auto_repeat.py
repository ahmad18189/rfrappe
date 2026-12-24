"""frappe:frappe/automation/doctype/auto_repeat/auto_repeat.py: how many months or days each frequency has
(BOT-03 batch 6b2). The controller and the rest of the module are not built."""

month_map = {"Monthly": 1, "Quarterly": 3, "Half-yearly": 6, "Yearly": 12}
day_map = {"Daily": 1, "Weekly": 7, "Fortnightly": 14}
week_map = {
	"Monday": 0,
	"Tuesday": 1,
	"Wednesday": 2,
	"Thursday": 3,
	"Friday": 4,
	"Saturday": 5,
	"Sunday": 6,
}


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(
		f"frappe.automation.doctype.auto_repeat.auto_repeat.{name} is not implemented in RFrappe yet"
	)
