"""`frappe.client` (frappe:frappe/client.py): the whitelisted calls RFrappe serves. Each is stock's
sequence of document calls, every one of which Rust runs (load, permission, save, delete); the
rest of the module is not built. `get_list` needs `frappe.desk.reportview.validate_args`, which
is not built, so it stays unresolved (docs/catalog/batch-4a-deviations.txt)."""

import json

import frappe


@frappe.whitelist()
def get(doctype, name=None, filters=None, parent=None):
	"""frappe:frappe/client.py:95-118."""
	if name:
		doc = frappe.get_doc(doctype, name)
	elif filters or filters == {}:
		doc = frappe.get_doc(doctype, frappe.parse_json(filters))
	else:
		doc = frappe.get_doc(doctype)  # single

	doc.check_permission()
	doc.apply_fieldlevel_read_permissions()

	return doc.as_dict()


@frappe.whitelist(methods=["POST", "PUT"])
def set_value(doctype, name, fieldname, value=None):
	"""frappe:frappe/client.py:217-251."""
	import frappe.model

	if fieldname in (frappe.model.default_fields + frappe.model.child_table_fields):
		frappe.throw(frappe._("Cannot edit standard fields"))

	if not value:
		values = fieldname
		if isinstance(fieldname, str):
			try:
				values = json.loads(fieldname)
			except ValueError:
				values = {fieldname: ""}
	else:
		values = {fieldname: value}

	# check for child table doctype
	if not frappe.get_meta(doctype).istable:
		doc = frappe.get_doc(doctype, name)
		doc.update(values)
	else:
		doc = frappe.db.get_value(doctype, name, ["parenttype", "parent"], as_dict=True)
		doc = frappe.get_doc(doc.parenttype, doc.parent)
		child = doc.getone({"doctype": doctype, "name": name})
		child.update(values)

	doc.save()

	return doc.copy_with_fieldlevel_read_permissions().as_dict()


@frappe.whitelist(methods=["POST", "PUT"])
def insert(doc=None):
	"""frappe:frappe/client.py:254-262."""
	if isinstance(doc, str):
		doc = json.loads(doc)

	return insert_doc(doc).copy_with_fieldlevel_read_permissions().as_dict()


@frappe.whitelist(methods=["DELETE", "POST"])
def delete(doctype, name):
	"""frappe:frappe/client.py:330-336."""
	delete_doc(doctype, name)


def insert_doc(doc):
	"""frappe:frappe/client.py:571-587."""
	doc = frappe._dict(doc)
	if frappe.is_table(doc.doctype):
		if not (doc.parenttype and doc.parent and doc.parentfield):
			frappe.throw(frappe._("Parenttype, Parent and Parentfield are required to insert a child record"))

		# inserting a child record
		parent = frappe.get_doc(doc.parenttype, doc.parent)
		parent.append(doc.parentfield, doc)
		parent.save()
		return parent

	return frappe.get_doc(doc).insert()


def delete_doc(doctype, name):
	"""frappe:frappe/client.py:590-610."""
	if frappe.is_table(doctype):
		values = frappe.db.get_value(doctype, name, ["parenttype", "parent", "parentfield"])
		if not values:
			raise frappe.DoesNotExistError(doctype=doctype)

		parenttype, parent, parentfield = values
		parent = frappe.get_doc(parenttype, parent)
		if not parent.has_permission("write"):
			raise frappe.DoesNotExistError(doctype=doctype)

		for row in parent.get(parentfield):
			if row.name == name:
				parent.remove(row)
				parent.save()
				break
	else:
		frappe.delete_doc(doctype, name, ignore_missing=False)


@frappe.whitelist(methods=["POST", "PUT"])
def submit(doc):
	"""frappe:frappe/client.py:304-314."""
	if isinstance(doc, str):
		doc = json.loads(doc)
	doc = frappe.get_doc(doc)
	doc.submit()
	return doc.copy_with_fieldlevel_read_permissions().as_dict()


@frappe.whitelist(methods=["POST", "PUT"])
def cancel(doctype, name):
	"""frappe:frappe/client.py:317-326."""
	wrapper = frappe.get_doc(doctype, name)
	wrapper.cancel()
	return wrapper.copy_with_fieldlevel_read_permissions().as_dict()


@frappe.whitelist(methods=["POST", "PUT"])
def rename_doc(doctype: str, old_name: str | int, new_name: str | int, merge: bool = False):
	"""frappe:frappe/client.py:292-300."""
	return frappe.rename_doc(doctype, old_name, new_name, merge=merge)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.client.{name} is not implemented in RFrappe yet")
