//! Role permission evaluation (ARC-01 permission decisions, M5).
//!
//! A port of `get_role_permissions` and the role half of `get_doc_permissions`
//! (`frappe:frappe/permissions.py:229-276,279-339`). The controller hooks (`has_permission` in
//! hooks.py), User Permissions and shares are evaluated by the caller, which calls back into
//! Python for the hooks and fails visibly where User Permissions or a share would decide.

use crate::meta::{DocMeta, DocPerm};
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
}

impl RolePerms {
    pub fn get(&self, ptype: &str) -> bool {
        self.perms.get(ptype).copied().unwrap_or(false)
    }
}

/// `get_role_permissions` (`frappe:frappe/permissions.py:279-339`) for a user who is not
/// Administrator. Only rows at permlevel 0 of the user's roles apply.
pub fn role_permissions(perms: &[DocPerm], roles: &[String], is_owner: bool) -> RolePerms {
    let applicable: Vec<&DocPerm> = perms
        .iter()
        .filter(|p| roles.contains(&p.role) && p.permlevel == 0)
        .collect();
    let has_if_owner_enabled = applicable.iter().any(|p| p.if_owner);
    let mut out = RolePerms {
        has_if_owner_enabled,
        ..Default::default()
    };
    for &ptype in STD_RIGHTS {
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

/// `allow_everything` (`frappe:frappe/permissions.py:791-793`).
pub fn allow_everything() -> RolePerms {
    RolePerms {
        perms: STD_RIGHTS.iter().map(|r| (r.to_string(), true)).collect(),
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
}
