"""qa_m5's notification_config hook (BOT-03 batch 4b, tools/docs4b_qa_cases.py): an app config
as ERPNext's (erpnext/hooks.py:116), so every save goes through clear_doctype_notifications with
an app's config merged in."""


def get_notification_config():
	return {
		"for_doctype": {"M5 Order": {"docstatus": 0}, "M5 Note": "qa_m5.notifications.count_notes"},
		"for_module": {"QA M5": "qa_m5.notifications.count_notes"},
	}


def count_notes(as_list=False):
	return 0
