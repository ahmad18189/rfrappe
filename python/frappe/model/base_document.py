"""frappe:frappe/model/base_document.py: kept for backward compatibility, everything lives in
`frappe.model.document`. Stock's `_reconstruct_extended_instance` (for pickles made before the
merge) is not built: RFrappe never reads stock's pickled documents (decision 0005)."""

from frappe.model.document import *  # noqa: F403
