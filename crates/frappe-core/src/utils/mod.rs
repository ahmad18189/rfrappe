//! `frappe.utils` (BOT-03 batch 1a): the logic of the helpers ERPNext, CRM and HRMS import from
//! `frappe.utils`, `frappe.utils.data` and their siblings, as pure kernels. The PyO3 layer
//! (`frappe-py/src/utils.rs`) converts Python values, reads the site, and calls Python's own
//! types and the third-party libraries exactly where stock does.

pub mod allow;
pub mod date;
pub mod num;
pub mod text;
