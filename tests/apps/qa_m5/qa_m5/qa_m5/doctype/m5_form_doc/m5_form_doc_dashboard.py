from frappe import _


def get_data():
	return {
		"fieldname": "form_doc",
		"internal_links": {"M5 Order": "order", "M5 Form Label": ["lines", "label_ref"]},
		"internal_and_external_links": {"M5 Form Submit": "submit_ref"},
		"non_standard_fieldnames": {"M5 Sub Link": "ref_name"},
		"dynamic_links": {"ref_name": ["M5 Form Doc", "ref_type"]},
		"transactions": [
			{"label": _("Reference"), "items": ["M5 Order", "M5 Form Label", "M5 Form Submit"]},
			{"label": "Links", "items": ["M5 Form Link", "M5 Sub Link"]},
			{"label": "Twins", "items": ["M5 Form Twin", "M5 Form Hidden"]},
		],
	}
