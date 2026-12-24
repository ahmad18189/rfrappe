// q5c form script
{% include "qa_m5/public/js/q5c_part.js" %}
frappe.ui.form.on("M5 Form Doc", {
	refresh(frm) {
		q5c_part(frm);
	},
});
