//! The rest of `install_app("frappe")` (frappe:frappe/installer.py:296-399) and `_new_site`'s
//! last write (`:115`): the installed-apps record, the Flow hooks, the scheduled job types, the
//! dashboards and the scheduler switch. Values only Python can evaluate (the hooks, the version,
//! Flow's tools and skills) arrive in `inputs`, from `install_inputs.py` (decision 0003).
//!
//! Every hook that writes nothing on a fresh Frappe site is checked for that, and fails visibly
//! when its inputs would make it write.

use super::{import_record, set_default, Db};
use frappe_core::records::{self, Meta};
use mysql::prelude::Queryable;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

pub struct Install<'a, 'n> {
    pub db: &'a mut Db,
    pub metas: &'a HashMap<String, Meta>,
    pub new_name: &'n mut dyn FnMut() -> String,
    pub app: &'a Path,
    pub app_name: &'a str,
    pub inputs: &'a Value,
    /// The site folder, whose `site_config.json` the install updates; None builds only the
    /// database.
    pub site_path: Option<&'a Path>,
    pub written: Vec<(String, usize)>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Python's `str.title()`: a cased character after an uncased one is upper case, the others lower.
pub fn py_title(text: &str) -> String {
    let mut out = String::new();
    let mut previous_cased = false;
    for c in text.chars() {
        let cased = c.is_lowercase() || c.is_uppercase();
        if cased && !previous_cased {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        previous_cased = cased;
    }
    out
}

impl Install<'_, '_> {
    fn hook(&self, name: &str) -> Option<&Value> {
        self.inputs["hooks"].get(name).filter(|v| !v.is_null())
    }

    fn hook_list(&self, name: &str) -> Vec<String> {
        match self.hook(name) {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => Vec::new(),
        }
    }

    fn insert(&mut self, doctype: &str, values: &[(String, String)]) -> Result<(), String> {
        let pairs: Vec<(&str, &str)> = values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let no_columns = |_: &str| Vec::new();
        let mut ctx = super::new_ctx(self.db, self.metas, &no_columns, self.new_name);
        for row in records::new_doc_rows(doctype, &pairs, &mut ctx)? {
            self.db.insert(&row)?;
        }
        self.count(doctype);
        Ok(())
    }

    fn count(&mut self, doctype: &str) {
        match self.written.iter_mut().find(|(d, _)| d == doctype) {
            Some((_, n)) => *n += 1,
            None => self.written.push((doctype.to_string(), 1)),
        }
    }

    fn exists(&mut self, doctype: &str, name: &str) -> bool {
        self.db.exists(doctype, name)
    }

    /// `frappe.db.set_single_value` (frappe:frappe/database/database.py:862-891): the fields,
    /// with `modified` and `modified_by`, replace their Singles rows. No controller runs.
    fn set_single_value(&mut self, doctype: &str, values: &[(&str, &str)]) -> Result<(), String> {
        let now = self.db.now();
        let mut all: Vec<(&str, String)> =
            values.iter().map(|(k, v)| (*k, v.to_string())).collect();
        all.push(("modified", now));
        all.push(("modified_by", "Administrator".into()));
        for (field, value) in &all {
            self.db
                .conn
                .exec_drop(
                    "delete from `tabSingles` where `doctype` = ? and `field` = ?",
                    (doctype, field),
                )
                .map_err(err)?;
            self.db
                .conn
                .exec_drop(
                    "insert into `tabSingles` (`doctype`, `field`, `value`) values (?, ?, ?)",
                    (doctype, field, value),
                )
                .map_err(err)?;
            self.db.statements += 2;
        }
        Ok(())
    }

    /// Saving a Single whose values are unchanged: only `modified` moves (`Document.save`).
    fn touch_single(&mut self, doctype: &str) -> Result<(), String> {
        let now = self.db.now();
        self.db
            .conn
            .exec_drop(
                "update `tabSingles` set `value` = ? where `doctype` = ? and `field` = 'modified'",
                (now, doctype),
            )
            .map_err(err)?;
        self.db.statements += 1;
        Ok(())
    }

    fn single_value(&mut self, doctype: &str, field: &str) -> Result<Option<String>, String> {
        self.db
            .conn
            .exec_first(
                "select `value` from `tabSingles` where `doctype` = ? and `field` = ?",
                (doctype, field),
            )
            .map(Option::flatten)
            .map_err(err)
    }

    fn count_rows(&mut self, sql: &str) -> Result<usize, String> {
        let n: Option<usize> = self.db.conn.query_first(sql).map_err(err)?;
        Ok(n.unwrap_or(0))
    }

    /// `add_to_installed_apps` (frappe:frappe/installer.py:402-413): the `installed_apps` global
    /// default, then `Installed Applications.update_versions`
    /// (frappe:frappe/core/doctype/installed_applications/installed_applications.py:29-70).
    pub fn add_to_installed_apps(&mut self) -> Result<(), String> {
        let stored: Option<String> = self
            .db
            .conn
            .query_first(
                "select `defvalue` from `tabDefaultValue` \
                 where `parent` = '__global' and `defkey` = 'installed_apps'",
            )
            .map_err(err)?;
        let mut apps: Vec<String> = match &stored {
            Some(text) => serde_json::from_str(text).map_err(|e| format!("installed_apps: {e}"))?,
            None => Vec::new(),
        };
        if !apps.iter().any(|a| a == self.app_name) {
            apps.push(self.app_name.to_string());
            if stored.is_some() {
                return Err(
                    "add_to_installed_apps with apps already installed is not ported".into(),
                );
            }
            // json.dumps(installed_apps)
            let value = format!(
                "[{}]",
                apps.iter()
                    .map(|a| format!("\"{a}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            set_default(
                self.db,
                self.metas,
                self.new_name,
                "installed_apps",
                &value,
                "__global",
            )?;
            self.count("DefaultValue");
            // post_install runs init_singles, which already ran (frappe:frappe/installer.py:609-617).
        }

        // update_versions: get_app_wise_setup_details, then the rows rebuilt from the versions.
        let existing: Vec<(String, String)> = self
            .db
            .conn
            .query(
                "select `app_name`, cast(`is_setup_complete` as char) from `tabInstalled Application` \
                 where `has_setup_wizard` = 1",
            )
            .map_err(err)?;
        if !existing.is_empty() {
            return Err(
                "update_versions with installed applications already stored is not ported".into(),
            );
        }
        let branch = std::process::Command::new("git")
            .arg("-C")
            .arg(self.app.parent().ok_or("the app folder has no parent")?)
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if branch != "master" && self.hook(&format!("{branch}_version")).is_some() {
            return Err(format!(
                "a {branch}_version hook (branch_version) is not ported"
            ));
        }
        let version = self.inputs["version"]
            .as_str()
            .unwrap_or("0.0.1")
            .to_string();
        let (has_setup_wizard, mut setup_complete) = match self.app_name {
            "frappe" | "erpnext" => (1, 0),
            _ => (0, 0),
        };
        if self.app_name == "erpnext" {
            return Err("update_versions' has_company for erpnext is not ported".into());
        }
        if self.app_name == "frappe"
            && self.count_rows(
                "select count(*) from `tabUser` where `user_type` = 'System User' \
                 and `name` not in ('Administrator', 'Guest')",
            )? > 0
        {
            setup_complete = 1;
        }
        let name = (self.new_name)();
        let field = |k: &str, v: &str| (k.to_string(), v.to_string());
        self.insert(
            "Installed Application",
            &[
                field("name", &name),
                field("parent", "Installed Applications"),
                field("parenttype", "Installed Applications"),
                field("parentfield", "installed_applications"),
                field("idx", "1"),
                field("app_name", self.app_name),
                field(
                    "app_version",
                    if version.is_empty() {
                        "UNVERSIONED"
                    } else {
                        &version
                    },
                ),
                field(
                    "git_branch",
                    if branch.is_empty() {
                        "UNVERSIONED"
                    } else {
                        &branch
                    },
                ),
                field("has_setup_wizard", &has_setup_wizard.to_string()),
                field("is_setup_complete", &setup_complete.to_string()),
            ],
        )?;
        self.touch_single("Installed Applications")?;
        // frappe.is_setup_complete(): every frappe/erpnext row has is_setup_complete.
        let incomplete = self.count_rows(
            "select count(*) from `tabInstalled Application` \
             where `app_name` in ('frappe', 'erpnext') and not `is_setup_complete`",
        )?;
        let any = self.count_rows(
            "select count(*) from `tabInstalled Application` where `app_name` in ('frappe', 'erpnext')",
        )?;
        let complete = if any > 0 && incomplete == 0 { "1" } else { "0" };
        self.set_single_value("System Settings", &[("setup_complete", complete)])?;
        // _sync_installed_apps_to_site_config (frappe:frappe/installer.py:413,713-718).
        if let Some(site) = self.site_path {
            frappe_core::site::update_config(site, "installed_apps", Value::from(apps))?;
        }
        Ok(())
    }

    /// `Portal Settings.sync_menu` (frappe:frappe/website/doctype/portal_settings/portal_settings.py):
    /// with no `standard_portal_menu_items` hook there is nothing to add.
    pub fn sync_portal_menu(&mut self) -> Result<(), String> {
        if self
            .hook("standard_portal_menu_items")
            .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()))
        {
            return Err(
                "Portal Settings.sync_menu with standard_portal_menu_items is not ported".into(),
            );
        }
        Ok(())
    }

    /// Frappe's `after_install` hooks after `frappe.utils.install.after_install`
    /// (frappe:frappe/hooks.py:17-22).
    pub fn flow_after_install(&mut self) -> Result<(), String> {
        let known = [
            "frappe.utils.install.after_install",
            "frappe.flow.permissions.ensure_flow_role",
            "frappe.flow.assistant.sync_builtin_assistant",
            "frappe.flow.daemon.lifecycle.after_install",
        ];
        for hook in self.hook_list("after_install") {
            if !known.contains(&hook.as_str()) {
                return Err(format!("after_install hook {hook} is not ported"));
            }
        }
        // ensure_flow_role (frappe:frappe/flow/permissions.py:29-38).
        if !self.exists("Role", "Flow User") {
            return Err("ensure_flow_role creating the Flow User role is not ported".into());
        }
        self.sync_builtin_assistant()?;
        // frappe.flow.daemon.lifecycle.after_install (frappe:frappe/flow/daemon/lifecycle.py:65-68,
        // 96-99) writes no record: it adds `flow_server_secret` to site_config.json (BOT-01) and
        // starts the flow daemon, a process (`rbench start`).
        // provision_site: the site's flow server secret, generate_hash(length=48).
        match self.site_path {
            Some(site) => {
                let text = std::fs::read_to_string(site.join("site_config.json")).map_err(err)?;
                let config: serde_json::Map<String, Value> = serde_json::from_str(&text).map_err(err)?;
                if config.get("flow_server_secret").is_none_or(|v| v.as_str().is_none_or(str::is_empty)) {
                    let secret = frappe_core::site::generate_hash(48)?;
                    frappe_core::site::update_config(site, "flow_server_secret", Value::from(secret))?;
                }
                println!("    skip   flow daemon after_install: starting the daemon is a process (rbench start)");
            }
            None => println!(
                "    skip   flow daemon after_install: no --site-path, so no flow_server_secret; the daemon is a process"
            ),
        }
        Ok(())
    }

    /// `sync_builtin_assistant` (frappe:frappe/flow/assistant/assistant.py:101-132): Flow's own
    /// tools, the apps' skills, and the Assistant agent if an enabled Flow Model exists.
    fn sync_builtin_assistant(&mut self) -> Result<(), String> {
        let tools = self.inputs["builtin_tools"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for tool in &tools {
            self.ensure_tool(tool)?;
        }
        self.sync_skills()?;
        if self.count_rows("select count(*) from `tabFlow Model` where `enabled` = 1")? > 0 {
            return Err("sync_builtin_assistant with an enabled Flow Model (the Assistant agent) is not ported".into());
        }
        Ok(())
    }

    /// `_ensure_tool` (frappe:frappe/flow/lib/agent.py:173-210) for a new Imported tool; the
    /// controller only trims and checks (frappe:frappe/flow/doctype/flow_tool/flow_tool.py:41-50,83-87).
    fn ensure_tool(&mut self, tool: &Value) -> Result<(), String> {
        let text = |k: &str| {
            tool.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let flag = |k: &str| tool.get(k).and_then(Value::as_i64).unwrap_or(0).to_string();
        let import_path = text("import_path").trim().to_string();
        let tool_name = text("name");
        let name = format!(
            "{}/{}",
            import_path.split('.').next().unwrap_or_default(),
            tool_name
        );
        if self.exists("Flow Tool", &name) {
            let same: usize = self.count_rows(&format!(
                "select count(*) from `tabFlow Tool` where `name` = {} and `import_path` = {} \
                 and `description` = {} and `requires_confirmation` = {} and `background` = {} \
                 and `is_system_generated` = 1",
                quote(&name),
                quote(&import_path),
                quote(&text("description")),
                flag("requires_confirmation"),
                flag("background")
            ))?;
            if same == 1 {
                return Ok(());
            }
            return Err(format!("updating Flow Tool {name} is not ported"));
        }
        let field = |k: &str, v: String| (k.to_string(), v);
        self.insert(
            "Flow Tool",
            &[
                field("name", name.clone()),
                field("slug", name.trim().to_string()),
                field(
                    "title",
                    py_title(&tool_name.replace('_', " ")).trim().to_string(),
                ),
                field("type", "Imported".into()),
                field("import_path", import_path),
                field("description", text("description")),
                field("requires_confirmation", flag("requires_confirmation")),
                field("background", flag("background")),
                field("is_system_generated", "1".into()),
            ],
        )
    }

    /// `sync_skills` (frappe:frappe/flow/doctype/flow_skill/flow_skill.py:164-225) for new skills.
    fn sync_skills(&mut self) -> Result<(), String> {
        let skills = self.inputs["skills"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for skill in &skills {
            let text = |k: &str| {
                skill
                    .get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let name = text("name");
            if let Some(reason) = skill.get("skipped").and_then(Value::as_str) {
                println!("    skip   Flow Skill {name}: {reason}");
                continue;
            }
            if self.exists("Flow Skill", &name) {
                let same = self.count_rows(&format!(
                    "select count(*) from `tabFlow Skill` where `name` = {} and `app` = {} \
                     and `description` = {} and `instructions` = {} and `is_system_generated` = 1",
                    quote(&name),
                    quote(self.app_name),
                    quote(&text("description")),
                    quote(&text("instructions"))
                ))?;
                if same == 1 {
                    continue;
                }
                return Err(format!("updating Flow Skill {name} is not ported"));
            }
            if text("description").chars().count() > 1024 {
                return Err(format!(
                    "Flow Skill {name}: description must be at most 1024 characters"
                ));
            }
            let field = |k: &str, v: String| (k.to_string(), v);
            self.insert(
                "Flow Skill",
                &[
                    field("name", name.clone()),
                    field("title", name.clone()),
                    field("app", self.app_name.to_string()),
                    field("description", text("description")),
                    field("instructions", text("instructions")),
                    field("is_system_generated", "1".into()),
                ],
            )?;
        }
        let stale = self.count_rows(&format!(
            "select count(*) from `tabFlow Skill` where `is_system_generated` = 1 and `name` not in ({})",
            std::iter::once("''".to_string())
                .chain(skills.iter().filter_map(|s| s.get("name").and_then(Value::as_str)).map(quote))
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        if stale > 0 {
            return Err("sync_skills deleting skills gone from disk is not ported".into());
        }
        Ok(())
    }

    /// Frappe's `after_app_install` hooks (frappe:frappe/hooks.py:23-30), for the app itself.
    pub fn after_app_install(&mut self) -> Result<(), String> {
        for hook in self.hook_list("after_app_install") {
            match hook.as_str() {
                // create_desktop_icons_for_app (frappe:frappe/utils/install.py:192-209)
                "frappe.utils.install.create_desktop_icons_for_app" => {
                    if self
                        .single_value("Desktop Settings", "desktop_page")?
                        .as_deref()
                        == Some("Desktop Icons")
                    {
                        return Err(
                            "create_desktop_icons with the Desktop Icons page is not ported".into(),
                        );
                    }
                }
                // frappe.studio.sync.after_app_install (frappe:frappe/studio/sync.py:27-40)
                "frappe.studio.sync.after_app_install" => {
                    if self.inputs["studio_apps"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty())
                    {
                        return Err("syncing exported Studio apps is not ported".into());
                    }
                }
                // sync_assistant_skills runs sync_builtin_assistant again: rows already match.
                "frappe.flow.assistant.sync_assistant_skills" => self.sync_builtin_assistant()?,
                "frappe.flow.lib.agent.sync_agents" => {
                    if !self.hook_list("flow_agents").is_empty() {
                        return Err("sync_agents with flow_agents hooks is not ported".into());
                    }
                }
                "frappe.flow.lib.agent.sync_tools" => {
                    let tools = self.inputs["flow_tools"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    for tool in &tools {
                        if let Some(reason) = tool.get("skipped").and_then(Value::as_str) {
                            println!("    skip   Flow Tool {}: {reason}", tool["path"]);
                        } else {
                            self.ensure_tool(tool)?;
                        }
                    }
                }
                "frappe.flow.lib.trigger.sync_triggers" => {
                    if !self.hook_list("flow_triggers").is_empty() {
                        return Err("sync_triggers with flow_triggers hooks is not ported".into());
                    }
                    if self.count_rows(
                        "select count(*) from `tabFlow Trigger` where `is_system_generated` = 1",
                    )? > 0
                    {
                        return Err("sync_triggers deleting app triggers is not ported".into());
                    }
                }
                other => return Err(format!("after_app_install hook {other} is not ported")),
            }
        }
        Ok(())
    }

    /// `sync_jobs` (frappe:frappe/core/doctype/scheduled_job_type/scheduled_job_type.py:224-315).
    pub fn sync_jobs(&mut self) -> Result<(), String> {
        let events = self
            .hook("scheduler_events")
            .cloned()
            .unwrap_or(Value::Null);
        let resolves = self.inputs["scheduler_methods"].clone();
        let mut wanted: Vec<(String, String, String)> = Vec::new(); // frequency, method, cron format
        for (event_type, list) in events.as_object().into_iter().flatten() {
            match list {
                Value::Object(crons) => {
                    for (format, methods) in crons {
                        for m in methods
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                        {
                            wanted.push(("Cron".into(), m.into(), format.clone()));
                        }
                    }
                }
                _ => {
                    let frequency = py_title(&event_type.replace('_', " "));
                    for m in list
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        wanted.push((frequency.clone(), m.into(), String::new()));
                    }
                }
            }
        }
        for (frequency, method, cron_format) in &wanted {
            if resolves.get(method).and_then(Value::as_bool) != Some(true) {
                println!("    skip   {method} is not a valid method");
                continue;
            }
            let found = self.count_rows(&format!(
                "select count(*) from `tabScheduled Job Type` where `method` = {}",
                quote(method)
            ))?;
            if found > 0 {
                return Err(
                    "sync_jobs updating an existing Scheduled Job Type is not ported".into(),
                );
            }
            if frequency == "Cron" && cron_format.is_empty() {
                return Err(format!(
                    "{method}: Cron format is required for job types with Cron frequency."
                ));
            }
            let name = (self.new_name)();
            let mut values = vec![
                ("name".to_string(), name),
                ("method".to_string(), method.clone()),
                ("cron_format".to_string(), cron_format.clone()),
                ("frequency".to_string(), frequency.clone()),
            ];
            // validate: every frequency but All and Cron is logged.
            if frequency != "All" && frequency != "Cron" {
                values.push(("create_log".into(), "1".into()));
            }
            self.insert("Scheduled Job Type", &values)?;
        }
        // clear_events: a fresh site has no job types the hooks no longer list.
        let stale = self.count_rows(&format!(
            "select count(*) from `tabScheduled Job Type` where `server_script` is null \
             and `scheduler_event` is null and `method` not in ({})",
            std::iter::once("''".to_string())
                .chain(wanted.iter().map(|(_, m, _)| quote(m)))
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        if stale > 0 {
            return Err("sync_jobs' clear_events deleting job types is not ported".into());
        }
        Ok(())
    }

    /// `sync_fixtures` and `sync_customizations` (frappe:frappe/utils/fixtures.py:33,
    /// frappe:frappe/modules/utils.py): Frappe ships no fixtures folder and no module `custom`
    /// folder, and has no `after_sync` hooks.
    pub fn fixtures_and_customizations(&mut self, modules: &[String]) -> Result<(), String> {
        if self.app.join("fixtures").exists() || self.hook("fixtures").is_some() {
            return Err("sync_fixtures is not ported".into());
        }
        for module in modules {
            if self.app.join(scrub(module)).join("custom").exists() {
                return Err(format!(
                    "sync_customizations for module {module} is not ported"
                ));
            }
        }
        if !self.hook_list("after_sync").is_empty() {
            return Err("after_sync hooks are not ported".into());
        }
        Ok(())
    }

    /// `sync_dashboards` (frappe:frappe/utils/dashboard.py:96-127): each module's
    /// `<module>_dashboard`, `dashboard_chart` and `number_card` records, imported like the
    /// record files of the sync.
    pub fn sync_dashboards(&mut self, modules: &[String]) -> Result<(), String> {
        for module in modules {
            let module_dir = self.app.join(scrub(module));
            for folder in [
                format!("{}_dashboard", scrub(module)),
                "dashboard_chart".into(),
                "number_card".into(),
            ] {
                let path = module_dir.join(&folder);
                let Ok(entries) = std::fs::read_dir(&path) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let leaf = entry.file_name().to_string_lossy().into_owned();
                    if !entry.path().is_dir() || leaf == "__pycache__" {
                        continue;
                    }
                    let file = entry.path().join(format!("{leaf}.json"));
                    if !file.exists() {
                        return Err(format!("{}: missing", file.display()));
                    }
                    if let Some(doctype) = import_record(self.db, self.metas, self.new_name, &file)?
                    {
                        self.count(&doctype);
                    }
                }
            }
        }
        Ok(())
    }

    /// `_new_site`'s `toggle_scheduler(enable_scheduler)` (frappe:frappe/installer.py:73-77,115;
    /// frappe:frappe/utils/scheduler.py:183-184). A site that did not exist before reads as
    /// disabled (`_is_scheduler_enabled`, frappe:frappe/installer.py:26-37).
    pub fn toggle_scheduler(&mut self) -> Result<(), String> {
        self.set_single_value("System Settings", &[("enable_scheduler", "0")])
    }
}

fn scrub(text: &str) -> String {
    text.replace([' ', '-'], "_").to_lowercase()
}

/// A MariaDB string literal.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_like_python() {
        assert_eq!(py_title("call api"), "Call Api");
        assert_eq!(py_title("hourly maintenance"), "Hourly Maintenance");
        assert_eq!(py_title("a2b web_FETCH"), "A2B Web_Fetch");
    }
}
