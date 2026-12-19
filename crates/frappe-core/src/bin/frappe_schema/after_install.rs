//! `after_install` for Frappe (frappe:frappe/utils/install.py:25-65), without the geo data and
//! languages, which `install_data` writes: the user types, the two users and the basic records,
//! the home folder, Print Settings, Administrator's roles and password, the setup-wizard home
//! page, the navbar items and the notification types and templates.

use super::{new_ctx, set_default, Db};
use frappe_core::controllers;
use frappe_core::records::{self, Meta};
use mysql::prelude::Queryable;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

pub struct Inputs<'a> {
    /// `frappe.get_hooks()` for the site's apps, evaluated by Python (decision 0003).
    pub hooks: &'a Value,
    pub admin_password: &'a str,
}

struct Writer<'a, 'n> {
    db: &'a mut Db,
    metas: &'a HashMap<String, Meta>,
    new_name: &'n mut dyn FnMut() -> String,
    written: Vec<(String, usize)>,
}

impl Writer<'_, '_> {
    fn name(&mut self) -> String {
        (self.new_name)()
    }

    /// `get_doc(values).insert()`: the values, `new_doc`'s defaults, then the rows.
    fn insert(&mut self, doctype: &str, values: &[(&str, &str)]) -> Result<(), String> {
        let no_columns = |_: &str| Vec::new();
        let mut ctx = new_ctx(self.db, self.metas, &no_columns, self.new_name);
        let rows = records::new_doc_rows(doctype, values, &mut ctx)?;
        for row in &rows {
            self.db.insert(row)?;
        }
        match self.written.iter_mut().find(|(d, _)| d == doctype) {
            Some((_, n)) => *n += 1,
            None => self.written.push((doctype.to_string(), 1)),
        }
        Ok(())
    }

    fn exists(&mut self, doctype: &str, name: &str) -> bool {
        self.db.exists(doctype, name)
    }
}

fn map(values: &[(&str, &str)]) -> serde_json::Map<String, Value> {
    values
        .iter()
        .map(|(k, v)| (k.to_string(), Value::String(v.to_string())))
        .collect()
}

/// The document's set values as pairs; a value set to None is left out (stored as NULL).
fn pairs(doc: &serde_json::Map<String, Value>) -> Vec<(String, String)> {
    doc.iter()
        .filter_map(|(k, v)| records::scalar(v).map(|s| (k.clone(), s)))
        .collect()
}

pub fn after_install(
    db: &mut Db,
    metas: &HashMap<String, Meta>,
    app: &Path,
    new_name: &mut dyn FnMut() -> String,
    inputs: &Inputs,
) -> Result<(), String> {
    let mut w = Writer {
        db,
        metas,
        new_name,
        written: Vec::new(),
    };

    // create_user_type (install.py:68-73).
    for user_type in ["System User", "Website User"] {
        if !w.exists("User Type", user_type) {
            w.insert("User Type", &[("name", user_type), ("is_standard", "1")])?;
        }
    }

    // install_basic_docs (install.py:76-130).
    for (user, email, role) in [
        ("Administrator", "admin@example.com", "Administrator"),
        ("Guest", "guest@example.com", "Guest"),
    ] {
        if w.exists("User", user) {
            continue;
        }
        let mut doc = map(&[
            ("name", user),
            ("first_name", user),
            ("email", email),
            ("enabled", "1"),
            ("thread_notify", "0"),
            ("send_me_a_copy", "0"),
        ]);
        // new_doc's defaults are in place before validate runs (`_set_defaults`).
        for (k, v) in records::new_doc_values(&w.metas["User"], &[])? {
            doc.entry(k).or_insert(Value::String(v));
        }
        let desk: Vec<(String, String)> =
            w.db.conn
                .query("select `name`, cast(`desk_access` as char) from `tabRole`")
                .map_err(|e| e.to_string())?;
        let standard: Vec<String> =
            w.db.conn
                .query("select `name` from `tabUser Type` where `is_standard` = 1")
                .map_err(|e| e.to_string())?;
        let taken: Vec<String> =
            w.db.conn
                .query("select `username` from `tabUser` where `username` is not null")
                .map_err(|e| e.to_string())?;
        controllers::validate_new_user(
            &mut doc,
            &[role.to_string()],
            &|roles| {
                roles
                    .iter()
                    .any(|r| desk.iter().any(|(n, d)| n == r && d == "1"))
            },
            &|t| standard.iter().any(|s| s == t),
            &|u| taken.iter().any(|t| t == u),
        )?;
        let pairs = pairs(&doc);
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        w.insert("User", &pairs)?;
        let name = w.name();
        w.insert(
            "Has Role",
            &[
                ("name", &name),
                ("parent", user),
                ("parenttype", "User"),
                ("parentfield", "roles"),
                ("role", role),
                ("idx", "1"),
            ],
        )?;
        w.insert("Notification Settings", &[("name", user)])?;
    }
    for (state, icon, style) in [
        ("Pending", "question-sign", ""),
        ("Approved", "ok-sign", "Success"),
        ("Rejected", "remove", "Danger"),
    ] {
        if !w.exists("Workflow State", state) {
            w.insert(
                "Workflow State",
                &[
                    ("name", state),
                    ("workflow_state_name", state),
                    ("icon", icon),
                    ("style", style),
                ],
            )?;
        }
    }
    for action in ["Approve", "Reject", "Review"] {
        if !w.exists("Workflow Action Master", action) {
            w.insert(
                "Workflow Action Master",
                &[("name", action), ("workflow_action_name", action)],
            )?;
        }
    }
    for email in ["admin@example.com", "guest@example.com"] {
        let name = w.name();
        w.insert(
            "Email Unsubscribe",
            &[
                ("name", &name),
                ("email", email),
                ("global_unsubscribe", "1"),
            ],
        )?;
    }

    // make_home_folder (frappe:frappe/core/doctype/file/utils.py:26-39).
    for folder in [
        &[
            ("is_folder", "1"),
            ("is_home_folder", "1"),
            ("file_name", "Home"),
        ][..],
        &[
            ("folder", "Home"),
            ("is_folder", "1"),
            ("is_attachments_folder", "1"),
            ("file_name", "Attachments"),
        ][..],
    ] {
        let mut doc = map(folder);
        controllers::prepare_folder(&mut doc)?;
        let name = doc["name"].as_str().unwrap_or_default().to_string();
        if w.exists("File", &name) {
            continue; // insert(ignore_if_duplicate=True)
        }
        let pairs = pairs(&doc);
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        w.insert("File", &pairs)?;
    }

    // all roles to admin (install.py:40-41).
    let roles: Vec<String> =
        w.db.conn
            .query("select `name` from `tabRole`")
            .map_err(|e| e.to_string())?;
    let mut idx = 1;
    for role in roles.iter().filter(|r| *r != "Administrator") {
        idx += 1;
        let name = w.name();
        let idx_text = idx.to_string();
        w.insert(
            "Has Role",
            &[
                ("name", &name),
                ("parent", "Administrator"),
                ("parenttype", "User"),
                ("parentfield", "roles"),
                ("role", role),
                ("idx", &idx_text),
            ],
        )?;
    }

    // update_password (install.py:43-44, frappe:frappe/utils/password.py:137-170).
    let hashed = frappe_core::password::hash(inputs.admin_password)?;
    w.db.conn
        .exec_drop(
            "insert into `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
             values ('User', 'Administrator', 'password', ?, 0) \
             on duplicate key update `password` = ?, `encrypted` = 0",
            (&hashed, &hashed),
        )
        .map_err(|e| e.to_string())?;
    w.db.statements += 1;

    // setup wizard home page (install.py:46-49).
    set_default(
        w.db,
        w.metas,
        w.new_name,
        "desktop:home_page",
        "setup-wizard",
        "__default",
    )?;

    // add_standard_navbar_items (install.py:173-189): the hooks' items, as Navbar Item rows.
    let list = |key: &str| -> Vec<serde_json::Map<String, Value>> {
        inputs
            .hooks
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_object().cloned()).collect())
            .unwrap_or_default()
    };
    for (field, hook) in [
        ("settings_dropdown", "standard_navbar_items"),
        ("help_dropdown", "standard_help_items"),
    ] {
        for (i, item) in list(hook).iter().enumerate() {
            let name = w.name();
            let idx = (i + 1).to_string();
            let mut values: Vec<(String, String)> = vec![
                ("name".into(), name),
                ("parent".into(), "Navbar Settings".into()),
                ("parenttype".into(), "Navbar Settings".into()),
                ("parentfield".into(), field.into()),
                ("idx".into(), idx),
            ];
            for (k, v) in item {
                if let Some(s) = records::scalar(v) {
                    values.push((k.clone(), s));
                }
            }
            let pairs: Vec<(&str, &str)> = values
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            w.insert("Navbar Item", &pairs)?;
        }
    }

    // install_notification_types (frappe:frappe/desk/doctype/notification_type/notification_type.py:14-20,48-60).
    for type_name in ["Mention", "Energy Point", "Assignment", "Share", "Alert"] {
        if !w.exists("Notification Type", type_name) {
            w.insert(
                "Notification Type",
                &[("name", type_name), ("type_name", type_name)],
            )?;
        }
    }

    // install_notification_templates (frappe:frappe/email/doctype/notification/notification.py:976-1045).
    let dir = app.join("email/doctype/notification/templates");
    let mut folders: Vec<_> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .collect();
    folders.sort_by_key(|e| e.file_name());
    for folder in folders {
        let stem = folder.file_name().to_string_lossy().to_string();
        let json = folder.path().join(format!("{stem}.json"));
        let Ok(text) = std::fs::read_to_string(&json) else {
            continue;
        };
        let mut template: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", json.display()))?;
        let ext = match template
            .get("message_type")
            .and_then(Value::as_str)
            .unwrap_or("HTML")
        {
            "Markdown" => ".md",
            "Plain Text" => ".txt",
            _ => ".html",
        };
        if let Ok(message) = std::fs::read_to_string(folder.path().join(format!("{stem}{ext}"))) {
            if !message.is_empty() {
                template["message"] = Value::String(message);
            }
        }
        let name = template
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if name.is_empty() || w.exists("Notification", &name) {
            continue;
        }
        let map = template.as_object().cloned().unwrap_or_default();
        let mut values: Vec<(String, String)> = vec![
            ("is_standard".into(), "0".into()),
            ("owner".into(), "Administrator".into()),
        ];
        for (k, v) in &map {
            if k == "recipients" {
                continue;
            }
            if let Some(s) = records::scalar(v).filter(|_| !v.is_array() && !v.is_object()) {
                values.push((k.clone(), s));
            }
        }
        let pairs: Vec<(&str, &str)> = values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        w.insert("Notification", &pairs)?;
        for (i, r) in map
            .get("recipients")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let child = w.name();
            let idx = (i + 1).to_string();
            let mut values: Vec<(String, String)> = vec![
                ("name".into(), child),
                ("parent".into(), name.clone()),
                ("parenttype".into(), "Notification".into()),
                ("parentfield".into(), "recipients".into()),
                ("idx".into(), idx),
            ];
            for (k, v) in r.as_object().into_iter().flatten() {
                if let Some(s) = records::scalar(v) {
                    values.push((k.clone(), s));
                }
            }
            let pairs: Vec<(&str, &str)> = values
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            w.insert("Notification Recipient", &pairs)?;
        }
    }

    let summary: Vec<String> = w.written.iter().map(|(d, n)| format!("{d} x{n}")).collect();
    println!("    after  {}", summary.join(", "));
    Ok(())
}
