//! Role permission evaluation (ARC-01 permission decisions, M5).
//!
//! A port of `get_role_permissions` and the role half of `get_doc_permissions`
//! (`frappe:frappe/permissions.py:229-276,279-339`). The controller hooks (`has_permission` in
//! hooks.py), User Permissions and shares are evaluated by the caller, which calls back into
//! Python for the hooks and fails visibly where User Permissions or a share would decide.

use crate::meta::{DocField, DocMeta, DocPerm};
use std::collections::BTreeMap;

/// `frappe:frappe/permissions.py:13-29`.
pub const STD_RIGHTS: &[&str] = &[
    "select", "read", "write", "create", "delete", "submit", "cancel", "amend", "print", "email",
    "report", "import", "export", "share",
];
/// The rights a share can grant (`frappe:frappe/permissions.py:181`).
pub const SHARE_RIGHTS: &[&str] = &["read", "write", "share", "submit", "email", "print"];
pub const GUEST_ROLE: &str = "Guest";
pub const ALL_USER_ROLE: &str = "All";
pub const SYSTEM_USER_ROLE: &str = "Desk User";
pub const ADMIN_ROLE: &str = "Administrator";
/// `frappe:frappe/permissions.py:40`.
pub const AUTOMATIC_ROLES: &[&str] = &[GUEST_ROLE, ALL_USER_ROLE, SYSTEM_USER_ROLE, ADMIN_ROLE];

/// The evaluated role permissions of one DocType for one user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RolePerms {
    pub perms: BTreeMap<String, bool>,
    pub if_owner: BTreeMap<String, bool>,
    pub has_if_owner_enabled: bool,
    /// The rights in the order stock evaluates them (`get_rights(doctype)`), so the dict a
    /// caller sees has stock's key order.
    pub order: Vec<String>,
}

impl RolePerms {
    pub fn get(&self, ptype: &str) -> bool {
        self.perms.get(ptype).copied().unwrap_or(false)
    }
}

/// `get_rights(doctype)` (`frappe:frappe/permissions.py:784-788`): the standard rights, then the
/// DocType's custom Permission Types.
pub fn rights(custom: &[String]) -> Vec<String> {
    STD_RIGHTS
        .iter()
        .map(|r| r.to_string())
        .chain(custom.iter().cloned())
        .collect()
}

/// `get_role_permissions` (`frappe:frappe/permissions.py:279-339`) for a user who is not
/// Administrator. Only rows at permlevel 0 of the user's roles apply.
pub fn role_permissions(perms: &[DocPerm], roles: &[String], is_owner: bool) -> RolePerms {
    role_permissions_for(perms, roles, is_owner, &rights(&[]))
}

/// `get_role_permissions` over the given rights (`get_rights(doctype)`).
pub fn role_permissions_for(
    perms: &[DocPerm],
    roles: &[String],
    is_owner: bool,
    rights: &[String],
) -> RolePerms {
    let applicable: Vec<&DocPerm> = perms
        .iter()
        .filter(|p| roles.contains(&p.role) && p.permlevel == 0)
        .collect();
    let has_if_owner_enabled = applicable.iter().any(|p| p.if_owner);
    let mut out = RolePerms {
        has_if_owner_enabled,
        order: rights.to_vec(),
        ..Default::default()
    };
    for ptype in rights {
        let ptype = ptype.as_str();
        let pvalue = applicable.iter().any(|p| p.has(ptype));
        out.perms.insert(ptype.into(), pvalue);
        let without_if_owner = applicable.iter().any(|p| p.has(ptype) && !p.if_owner);
        if pvalue && has_if_owner_enabled && !without_if_owner && ptype != "create" {
            out.if_owner.insert(ptype.into(), is_owner);
            out.perms
                .insert(ptype.into(), matches!(ptype, "select" | "read"));
        }
    }
    out
}

/// `Engine.requires_owner_constraint` (`frappe:frappe/database/query.py:1826-1841`): whether
/// select or read is available only to the creator.
pub fn requires_owner_constraint(perms: &RolePerms) -> bool {
    if !perms.has_if_owner_enabled || perms.if_owner.is_empty() {
        return false;
    }
    for ptype in ["select", "read"] {
        if perms.get(ptype) && !perms.if_owner.contains_key(ptype) {
            return false;
        }
    }
    true
}

/// `Meta.get_permlevel_access` (`frappe:frappe/model/meta.py:746-753`): the permlevels, in
/// first-seen order, at which one of the user's roles has `permission_type`.
pub fn permlevel_access(perms: &[DocPerm], roles: &[String], permission_type: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for p in perms {
        if roles.contains(&p.role) && p.has(permission_type) && !out.contains(&p.permlevel) {
            out.push(p.permlevel);
        }
    }
    out
}

/// `get_masked_fields` (`frappe:frappe/model/meta.py:195-214`) after its cache lookup: the
/// fields with `mask` set whose permlevel the user cannot unmask.
pub fn masked_fields<'a>(meta: &'a DocMeta, mask_access: &[i64]) -> Vec<&'a DocField> {
    meta.fields
        .iter()
        .filter(|df| df.mask && !mask_access.contains(&df.permlevel))
        .collect()
}

/// How `mask_field_value` (`frappe:frappe/model/utils/mask.py:6-42`) masks a field's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mask {
    /// First three characters and `XXXXXX`, or as many `X` as characters when three or fewer.
    Phone,
    /// `XXXXXX@` and the domain, or `XXXXXX` without one.
    Email,
    Fixed(&'static str),
}

/// The masking pattern of a field (`frappe:frappe/model/utils/mask.py:27-42`).
pub fn mask_kind(fieldtype: &str, options: Option<&str>) -> Mask {
    match (fieldtype, options) {
        ("Data", Some("Phone")) => Mask::Phone,
        ("Data", Some("Email")) => Mask::Email,
        ("Date", _) => Mask::Fixed("XX-XX-XXXX"),
        ("Time", _) => Mask::Fixed("XX:XX"),
        ("Datetime", _) => Mask::Fixed("XX-XX-XXXX XX:XX"),
        _ => Mask::Fixed("XXXXXXXX"),
    }
}

/// `mask_field_value` for a string value (`frappe:frappe/model/utils/mask.py:24-42`); Python's
/// `len` and slices count code points, as `chars` does.
pub fn mask_str(kind: Mask, val: &str) -> String {
    match kind {
        Mask::Phone => {
            let n = val.chars().count();
            if n > 3 {
                val.chars().take(3).collect::<String>() + "XXXXXX"
            } else {
                "X".repeat(n)
            }
        }
        Mask::Email => match val.split_once('@') {
            Some((_, rest)) => format!("XXXXXX@{}", rest.split('@').next().unwrap_or("")),
            None => "XXXXXX".into(),
        },
        Mask::Fixed(text) => text.into(),
    }
}

/// `get_permitted_fields` (`frappe:frappe/model/__init__.py:219-264`) after the meta lookup:
/// `permitted` is `meta.get_permitted_fieldnames(...)`. `None` when every valid column is
/// permitted (a core DocType other than User, or one with only default fields).
pub fn permitted_fields(
    meta: &DocMeta,
    is_core: bool,
    permission_type: &str,
    permitted: &[String],
) -> Vec<String> {
    let valid = meta.valid_columns();
    if is_core && meta.name != "User" {
        return valid;
    }
    let default_fields = crate::meta::DEFAULT_FIELDS;
    if valid
        .iter()
        .all(|c| c == "doctype" || default_fields.contains(&c.as_str()))
    {
        return valid;
    }
    let mut out: Vec<String> = default_fields.iter().map(|f| f.to_string()).collect();
    if permission_type == "select" {
        out.extend(permitted.iter().cloned());
        return out;
    }
    out.extend(
        crate::meta::OPTIONAL_FIELDS
            .iter()
            .filter(|f| valid.iter().any(|c| c == *f))
            .map(|f| f.to_string()),
    );
    if permitted.is_empty() {
        return out;
    }
    if meta.istable {
        out.extend(
            crate::meta::CHILD_TABLE_FIELDS
                .iter()
                .map(|f| f.to_string()),
        );
    }
    out.extend(permitted.iter().cloned());
    out
}

/// `allow_everything` (`frappe:frappe/permissions.py:791-793`).
pub fn allow_everything() -> RolePerms {
    RolePerms {
        perms: STD_RIGHTS.iter().map(|r| (r.to_string(), true)).collect(),
        order: rights(&[]),
        ..Default::default()
    }
}

/// The role part of `get_doc_permissions` (`frappe:frappe/permissions.py:229-276`), after the
/// controller hooks allowed it and with no User Permission applying: the role permissions with
/// `submit` off for a DocType that is not submittable, `import` off unless importable, and the
/// owner's permissions applied on top when `if_owner` is in use.
pub fn doc_permission(meta: &DocMeta, roles: &[String], is_owner: bool, ptype: &str) -> bool {
    let mut perms = role_permissions(&meta.permissions, roles, is_owner);
    if !meta.is_submittable {
        perms.perms.insert("submit".into(), false);
    }
    if !meta.allow_import {
        perms.perms.insert("import".into(), false);
    }
    if perms.has_if_owner_enabled {
        let owner = perms.if_owner.clone();
        perms.perms.extend(owner);
    }
    perms.get(ptype)
}

/// `has_permission` without a document (`frappe:frappe/permissions.py:145-166`).
pub fn doctype_permission(meta: &DocMeta, roles: &[String], ptype: &str) -> bool {
    if ptype == "submit" && !meta.is_submittable {
        return false;
    }
    if ptype == "import" && !meta.allow_import {
        return false;
    }
    role_permissions(&meta.permissions, roles, false).get(ptype)
}

/// The user-role list `get_roles` builds for a user who is neither Guest nor Administrator
/// (`frappe:frappe/permissions.py:548-575`): the stored roles that are not automatic, then All and
/// Guest, then Desk User for a System User.
pub fn user_roles(stored: &[String], is_system_user: bool) -> Vec<String> {
    let mut roles: Vec<String> = stored
        .iter()
        .filter(|r| !AUTOMATIC_ROLES.contains(&r.as_str()))
        .cloned()
        .collect();
    roles.push(ALL_USER_ROLE.into());
    roles.push(GUEST_ROLE.into());
    if is_system_user {
        roles.push(SYSTEM_USER_ROLE.into());
    }
    roles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::tests::m5_order;

    fn perm(role: &str, rights: &[&str], if_owner: bool) -> DocPerm {
        DocPerm {
            role: role.into(),
            permlevel: 0,
            if_owner,
            rights: rights.iter().map(|r| (r.to_string(), true)).collect(),
        }
    }

    #[test]
    fn arc01_role_permissions_union_of_the_users_roles_at_permlevel_0() {
        let perms = [
            perm("A", &["read"], false),
            perm("B", &["write"], false),
            DocPerm {
                permlevel: 1,
                ..perm("A", &["delete"], false)
            },
        ];
        let got = role_permissions(&perms, &["A".into(), "B".into()], false);
        assert!(got.get("read") && got.get("write"));
        assert!(!got.get("delete"), "permlevel 1 rows do not count");
        assert!(!role_permissions(&perms, &["C".into()], false).get("read"));
    }

    #[test]
    fn arc01_if_owner_only_rights_need_ownership() {
        let perms = [perm("A", &["read", "write", "create"], true)];
        let roles = ["A".to_string()];
        let not_owner = role_permissions(&perms, &roles, false);
        assert!(not_owner.get("read"), "read stays so the list opens");
        assert!(!not_owner.get("write"));
        assert!(not_owner.get("create"), "create is never owner-only");
        assert_eq!(not_owner.if_owner.get("write"), Some(&false));
        let mut meta = m5_order();
        meta.permissions = perms.to_vec();
        assert!(doc_permission(&meta, &roles, true, "write"));
        assert!(!doc_permission(&meta, &roles, false, "write"));
    }

    #[test]
    fn arc01_submit_needs_a_submittable_doctype() {
        let mut meta = m5_order();
        let roles = ["M5 Clerk".to_string()];
        assert!(doc_permission(&meta, &roles, false, "submit"));
        assert!(doctype_permission(&meta, &roles, "submit"));
        meta.is_submittable = false;
        assert!(!doc_permission(&meta, &roles, false, "submit"));
        assert!(!doctype_permission(&meta, &roles, "submit"));
        assert!(!doctype_permission(&meta, &["Guest".to_string()], "create"));
    }

    #[test]
    fn arc01_user_roles_add_the_automatic_ones() {
        let got = user_roles(&["M5 Clerk".into(), "Guest".into()], true);
        assert_eq!(got, ["M5 Clerk", "All", "Guest", "Desk User"]);
        assert_eq!(user_roles(&[], false), ["All", "Guest"]);
    }

    #[test]
    fn bot03_requires_owner_constraint_when_read_is_owner_only() {
        let perms = [perm("A", &["read", "write", "create"], true)];
        let roles = ["A".to_string()];
        assert!(requires_owner_constraint(&role_permissions(
            &perms, &roles, false
        )));
        let both = [
            perm("A", &["read", "write", "create"], true),
            perm("B", &["read"], false),
        ];
        let roles = ["A".to_string(), "B".to_string()];
        assert!(!requires_owner_constraint(&role_permissions(
            &both, &roles, false
        )));
        assert!(!requires_owner_constraint(&role_permissions(
            &[perm("A", &["read"], false)],
            &["A".into()],
            false
        )));
    }

    #[test]
    fn bot03_custom_rights_and_key_order_follow_get_rights() {
        let mut p = perm("A", &["read"], false);
        p.rights.insert("approve".into(), true);
        let rights = rights(&["approve".to_string()]);
        let got = role_permissions_for(&[p], &["A".into()], false, &rights);
        assert!(got.get("approve") && got.get("read"));
        assert_eq!(got.order.last().map(String::as_str), Some("approve"));
        assert_eq!(&got.order[..2], ["select", "read"]);
    }

    #[test]
    fn bot03_permlevel_access_first_seen_order() {
        let mut p1 = perm("A", &["read"], false);
        p1.permlevel = 1;
        let perms = [p1, perm("A", &["read"], false), perm("B", &["read"], false)];
        assert_eq!(permlevel_access(&perms, &["A".into()], "read"), [1, 0]);
        assert!(permlevel_access(&perms, &["A".into()], "mask").is_empty());
    }

    #[test]
    fn bot03_mask_patterns_of_mask_field_value() {
        assert_eq!(
            mask_str(mask_kind("Data", Some("Phone")), "5551234567"),
            "555XXXXXX"
        );
        assert_eq!(mask_str(mask_kind("Data", Some("Phone")), "12"), "XX");
        assert_eq!(
            mask_str(mask_kind("Data", Some("Email")), "a@b.com"),
            "XXXXXX@b.com"
        );
        assert_eq!(
            mask_str(mask_kind("Data", Some("Email")), "a@b@c"),
            "XXXXXX@b"
        );
        assert_eq!(mask_str(mask_kind("Data", Some("Email")), "none"), "XXXXXX");
        assert_eq!(mask_str(mask_kind("Date", None), "x"), "XX-XX-XXXX");
        assert_eq!(mask_str(mask_kind("Time", None), "x"), "XX:XX");
        assert_eq!(
            mask_str(mask_kind("Datetime", None), "x"),
            "XX-XX-XXXX XX:XX"
        );
        assert_eq!(mask_str(mask_kind("Int", None), "x"), "XXXXXXXX");
    }

    #[test]
    fn bot03_permitted_fields_shapes() {
        let meta = m5_order();
        let read = permitted_fields(&meta, false, "read", &["title".into()]);
        assert_eq!(&read[..7], crate::meta::DEFAULT_FIELDS);
        assert_eq!(read.last().map(String::as_str), Some("title"));
        assert_eq!(permitted_fields(&meta, false, "read", &[]).len(), 7);
        assert_eq!(
            permitted_fields(&meta, true, "read", &[]),
            meta.valid_columns()
        );
        let select = permitted_fields(&meta, false, "select", &["name".into()]);
        assert_eq!(select.len(), 8);
    }
}
