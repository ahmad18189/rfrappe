# M5 stock contract (Frappe 16.66.0, read from the pinned source by frappe-expert; cite as given)

## Order of steps (each self.* call is an override point; Rust calls it through the instance)
run_method(m) (frappe:frappe/model/document.py:1570-1592): getattr(self, m) (controller method, outside
transaction-control depth, :1966), then doc_events[doctype][m], then doc_events["*"][m] (:1986-1988), each
handler called (doc, method) or (doc) by signature (:1971-1974), each with `_disable_transaction_control`
raised by 1 (:1968-1974); then run_notifications, run_webhooks, run_server_script_for_doc_event,
run_automations (:1587-1590).

insert() (:700-766, read it): flags; set("__islocal", True); _set_defaults; set_user_and_timestamp;
set_docstatus; check_permission("create"); check_if_latest; _validate_links; run_method("before_insert");
set_new_name (naming.py: run_method("before_naming") :153, Document Naming Rule :186, run_method("autoname")
:189, autoname options; children set_new_name too, doc.py:994); set_parent_in_children;
validate_higher_perm_levels; flags.in_insert=True; run_before_save_methods; _validate; set_docstatus;
flags.in_insert=False; db_insert; each child db_insert; reset_computed_child_tables; run_method("after_insert");
flags.in_insert=True; amended_from handling; relink_mismatched_files; run_post_save_methods; flags.in_insert=False;
delete __islocal/__unsaved; follow_created_documents.

run_before_save_methods (:1730-1750): reset_seen; before_validate (save and submit only); return if
flags.ignore_validate; save: validate, before_save; submit: validate, before_submit; cancel: before_cancel;
update_after_submit: before_update_after_submit; set_title_field.

run_post_save_methods (:1783-1808): save: on_update; submit: on_update then on_submit; cancel: on_cancel then
check_no_back_links_exist; update_after_submit: on_update_after_submit; then clear_cache, notify_update,
update_global_search, save_version, run_method("on_change").

save() -> _save() (:794-859, read it): insert() if __islocal or no name; check_if_locked; _set_defaults;
_restore_masked_fields_from_db; check_permission("write","save"); set_user_and_timestamp; set_docstatus;
check_if_latest; set_parent_in_children; set_name_in_children; validate_higher_perm_levels; _validate_links;
run_before_save_methods; _validate unless cancel (then set_workflow_state_on_cancel);
validate_update_after_submit if that action; set_docstatus; db_update; update_children;
reset_computed_child_tables; run_post_save_methods.
submit()/cancel() -> _submit/_cancel set docstatus 1/2 then self.save() (:1653-1681).

frappe.delete_doc (frappe:frappe/model/delete_doc.py:109-247): db.exists; get_value(for_update=True,
wait=False) = SELECT ... FOR UPDATE NOWAIT (query.py:360); get_doc (not for update); update_flags;
check_permission_and_not_submitted (:306-328; Administrator skips the permission check; deleting a
submitted doc: msgprint raise_exception=True -> ValidationError); run_method on_trash; flags.in_delete;
run_method on_change; link checks unless force (check_if_doc_is_linked + dynamic links); update_naming_series
(no-op for field:); DELETE parent WHERE name=%s; DELETE child WHERE parenttype=%s AND parent=%s (no
parentfield) (:273-293); run_method after_delete; remove_all (get_all File attached_to_doctype/name);
enqueue delete_dynamic_links after commit (now=frappe.in_test) (:209-224, body :542-558); DELETE __Auth WHERE
doctype=%s AND name=%s (utils/password.py:180-182); DELETE __global_search WHERE doctype=%s AND name=%s
(global_search.py:506); if Tag Link exists DELETE tabTag Link WHERE document_type=%s AND document_name=%s
(tag.py:141-144); unless delete_permanently add_to_deleted_document (:252-261: Deleted Document via
db_insert only: deleted_doctype, deleted_name, data=doc.as_json(), owner=session.user, modified_by,
creation=modified=now, restored=0, new_name NULL, name hash); unless in_patch: notify_update, insert_feed
(Comment insert; skipped when the class sets no_feed_on_delete, :595-614).
Link fields pointing to a doctype (rename_doc.py:458-514): DocField join DocType where options=dt,
fieldtype='Link', is_virtual=0 both sides; UNION Custom Field; UNION Property Setter property='options'.
Each link field: get_values(link_dt, {field: name}, name, docstatus) - any row blocks delete except
ignore_links_on_delete doctypes and itself (:388-391); Dynamic Link map counts docstatus != 2 (:424-513).
Error: throw("Cannot delete or cancel because {0} {1} is linked with {2} {3} {4}", LinkExistsError) (:526-539).
as_json: json.dumps(as_dict(), indent=1, sort_keys=True, separators=(",", ": "), ensure_ascii=True), datetimes
str(); as_dict = valid fields with nulls, "doctype", children lists of dicts with doctype, parent,
parentfield, parenttype; _user_tags/_liked_by only if truthy (document.py:2761-2812).

## Writes
db_insert/db_update/get_valid_dict now live in frappe/model/document.py (base_document.py is a re-export).
Columns: default_fields minus doctype (name, owner, creation, modified, modified_by, docstatus, idx), then
fields with fieldtype in data_fieldtypes, then parent, parentfield, parenttype for child tables (meta.py:128,
279-289; model/__init__.py:86-98). _user_tags/_comments/_assign/_liked_by/_seen never written (NULL).
Values (document.py:2638-2694): Int cint (None -> 0); Data/Link as given (None stays None, "" stays ""); a
unique field blank after cstr().strip() written as None; None with df.not_nullable -> default; datetimes str().
New doc template (create_new.py:31-45): owner=session.user, docstatus=0, static defaults; update_if_missing.
set_user_and_timestamp (:1039-1065): modified=now(), modified_by=session.user; creation and owner only when
is_new(); each child gets parent's modified/modified_by, owner/creation only if empty (a child added on a later
save gets the parent's original creation). _init_child sets parent, parenttype, parentfield, docstatus=0
(:2554-2560); set_parent_in_children (:1447-1451); set_docstatus copies parent docstatus to children (:1067-1072).
INSERT: one per parent then per child in order (doc.py:2879). Duplicate primary key: msgprint "{0} {1} already
exists", raise DuplicateEntryError(doctype, name, e) (:2896-2911), no rollback by Frappe; unique-key ->
UniqueValidationError(doctype, name, e) (:2981-2997). Hash collision retried 5x (:2830-2836).
Save: SELECT * FROM parent WHERE name=%s FOR UPDATE; for each table field SELECT * FROM child WHERE parent=%s
AND parenttype=%s AND parentfield=%s ORDER BY idx ASC FOR UPDATE (load via get_doc(for_update=True) in
check_if_latest, :513-521, 608-624, 1752-1772); UPDATE parent, all columns (:2947); children (:898-930): DELETE
FROM child WHERE parent=%s AND parenttype=%s AND parentfield=%s [AND name NOT IN (existing non-new names)],
every save; then per row db_update, which calls db_insert when __islocal or no name (:2928-2931). New =
__islocal, set by _init_child only when the incoming dict has no name (:2562-2564). idx: append sets
idx=len(table) when falsy (:2487-2488); save does not renumber.
check_if_latest (:1369-1400): previous=get_doc(dt,name,for_update=True); compare get_datetime(previous.modified)
with get_datetime(self._original_modified) (value before set_user_and_timestamp); mismatch msgprint
raise_exception=TimestampMismatchError; then check_docstatus_transition(previous.docstatus); on insert
check_docstatus_transition(0).
Docstatus transitions (:1402-1440), keyed by stored docstatus: 0->0 save; 0->1 submit (needs submit perm);
0->2 DocstatusTransitionError; 1->1 update_after_submit; 1->2 cancel (needs cancel perm); 1->0
DocstatusTransitionError; stored 2 -> raise ValidationError("Cannot edit cancelled document"). Insert with
docstatus 1 is a submit.

## Naming
Any given name discarded unless autoname prompt/UUID (naming.py:158-159). field:x -> stripped value; empty ->
throw("{label} is required") ValidationError, from set_new_name, before mandatory (naming.py:217-223, 581-587).
hash (naming.py:290-322): (request_part + ts_part + random7)[:10]; request_part = last char of monitor trace
uuid or ""; ts_part = base32hex(int(time*10) % 32**4) as 5 bytes, last 3 chars, lowercase; random7 =
b32hexencode(token_bytes(7))[:7].lower(); chars [0-9a-v]. Children with no autoname -> hash (:195-196).

## Permissions
has_permission True at once if flags.ignore_permissions (doc.py:648-649); ignore_permissions also skips
validate_higher_perm_levels (:1306) and the delete check (delete_doc.py:308). Administrator allowed before any
hook (permissions.py:108). Normal user, get_doc_permissions (permissions.py:229-276): role perms from
meta.permissions at permlevel 0 (:322), Custom DocPerm replaces DocPerm if any exist (meta.py:638-650);
if_owner; User Permissions (:266, 353+); share fallback (:181-185). has_controller_permissions
(permissions.py:483-500): methods = hooks[doctype] + hooks["*"], in reversed order; `if not result: return
bool(result)` - None DENIES; can only deny. Checks: insert create (doc.py:716); save write (:823); submit:
write + submit on current and previous; cancel write + cancel; delete delete (delete_doc.py:312).
PermissionError: check_permission -> check_doctype_permission -> has_permission(throw=True) raises bare
PermissionError with flags.error_message "No permission for ..." (__init__.py:658-664; permissions.py:924-938);
else raise_no_permission_to bare frappe.PermissionError, flags.error_message "You need the '{ptype}'
permission on {doctype} {name}..." (document.py:655-675).

## Validation
_validate (:1074-1104): parent: mandatory, data fields, selects, non-negative, rating, code, autoname field
sync, text-editor images, sanitize, passwords, workflow, length; children same list minus mandatory;
mandatory collected for parent and children together (:1473-1494) -> msgprint per field, raise
MandatoryError("[M5 Order, name]: item"); validate_set_only_once if not new. _validate_links skipped on cancel
or ignore_links (:1497); LinkValidationError("Could not find {label}: {value}") (:1510-1511), CancelledLinkError
for a cancelled target when submittable (:3152-3154). NonNegativeError("Value cannot be negative for M5 Order:
<b>Amount</b>"), child: "<b>M5 Order Item</b> Row #i: ..." (:1106-1126). Exceptions via msgprint raise cls(msg)
(utils/messages.py:47-58).

## Stock's own doc_events["*"] handlers (frappe:frappe/hooks.py doc_events) and their no-op predicates
All rebuilt as Rust checks that pass silently only when the predicate holds, else fail visibly
(NotImplementedError naming the handler):
- clear_doctype_notifications (desk/notifications.py:165-176): no-op unless dt in notification_config
  for_doctype (core: Error Log, Communication, ToDo, Event, Workflow Action; core/notifications.py:7-16);
  Redis only.
- process_workflow_actions (workflow_action.py:92-95): no-op if no Workflow {document_type: dt, is_active: 1}
  (model/workflow.py:35-41).
- attach_files_to_document (file/utils.py:346): no-op if meta has no Attach/Attach Image fields.
- assignment_rule.apply (assignment_rule.py:281-308): no-op if in_patch/in_install/in_setup_wizard, dt in
  log_types, or no Assignment Rule {document_type: dt, disabled: 0}.
- update_due_date (:378-401): no-op if no Assignment Rule {due_date_based_on set, document_type: dt,
  disabled: 0} (or flags).
- apply_permissions_for_non_standard_user_type (user_type.py:266-278): no-op if no User Type table, or no
  User Type is_standard 0 with apply_user_permission_on == dt.
- make_perm_log (permission_log.py:34-36): no-op unless the controller defines get_permission_log_options.
- sqlite_search update_doc_index/delete_doc_index (search/sqlite_search.py:2050-2060, 2079-2089): no-op unless a
  sqlite_search hook class lists dt; core registers none.
- flow.triggers.dispatch (flow/triggers/triggers.py:20-46,134-148): no-op unless Flow Trigger {event:
  "DocType Event", target_doctype: dt, enabled: 1, doc_event: method} (table may not exist).
- unlink_deleted_document (attachment_queue.py:136): no-op unless meta.enable_upload_first_workflow.
- evaluate_milestone (milestone_tracker.py:46-56): no-op unless Milestone Tracker {document_type: dt, disabled 0}.
- on_update_after_submit (hooks.py:250-255): process_workflow_actions, assignment_rule.apply, update_due_date,
  attach_files_to_document.
- run_method extras every event: Notification {enabled: 1, document_type: dt}; Webhook for dt; Server Script for
  dt (Document Event); Automation Flow enabled for dt (automation_engine/registry.py:33-45).
- has_permission hooks: core has none for "*" or M5 Order (hooks.py:174-204).
- After save: update_global_search no-op without in_global_search fields; save_version no-op when
  track_changes 0. insert: Document Follow only if User.follow_created_documents.
- Redis only: notify_update, clear_cache, notification count.

## Metadata
get_meta (meta.py:68-89): cache then build; Meta loads tabDocType and its child tables (DocField by idx,
DocPerm, ...), applies Custom Field (:408-424), Property Setter (:426+), Custom DocPerm (:638-650), links and
actions (:468) (:145-181).
