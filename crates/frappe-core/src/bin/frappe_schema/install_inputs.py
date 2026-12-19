"""What installing Frappe needs that only Python can evaluate (decision 0003), as one JSON line.

Run as `python -I -c <this file> <apps folder> <app>`. Nothing is written anywhere.

- hooks: the app's `hooks.py`, every member that is not a module, function or class and whose
  name does not start with `_` (frappe:frappe/__init__.py:991-1000). Any value JSON cannot carry
  fails visibly.
- version: `<app>.__version__` (frappe:frappe/utils/change_log.py:142-145).
- scheduler_methods: whether each scheduler event's dotted path resolves, as `frappe.get_attr`
  does it (frappe:frappe/core/doctype/scheduled_job_type/scheduled_job_type.py:262-266).
- flow_tools: each `flow_tools` hook resolved to its Tool's definition
  (frappe:frappe/flow/lib/agent.py:59-65,173-238).
- builtin_tools: for Frappe, Flow's own tools, which `sync_builtin_assistant` writes the same way
  (frappe:frappe/flow/tools/builtins.py:1367-1372, frappe:frappe/flow/assistant/assistant.py:101-114).
- studio_apps: the app's exported Studio app folders (frappe:frappe/studio/sync.py:27-40).
- skills: the app's `skills/<name>/SKILL.md`, read with Flow's own loader
  (frappe:frappe/flow/doctype/flow_skill/flow_skill.py:164-195).
"""

import importlib
import inspect
import json
import os
import sys

apps_dir, app = sys.argv[1], sys.argv[2]
sys.path.insert(0, apps_dir)


def plain(value, where):
    if value is None or isinstance(value, (str, bool, int, float)):
        return value
    if isinstance(value, (list, tuple)):
        return [plain(v, where) for v in value]
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            if not isinstance(k, str):
                raise SystemExit(f"{app} hook {where}: key {k!r} is not a string; not carried yet")
            out[k] = plain(v, f"{where}.{k}")
        return out
    raise SystemExit(f"{app} hook {where}: value of type {type(value).__name__} cannot be carried")


def resolves(path):
    try:
        module, _, attr = path.rpartition(".")
        getattr(importlib.import_module(module), attr)
        return True
    except Exception:
        return False


module = importlib.import_module(f"{app}.hooks")
hooks = {}
for name, value in inspect.getmembers(module):
    if name.startswith("_") or inspect.ismodule(value) or inspect.isfunction(value) or inspect.isclass(value):
        continue
    hooks[name] = plain(value, name)

scheduler_methods = {}
for event_type, events in (hooks.get("scheduler_events") or {}).items():
    for event in (sum(events.values(), []) if isinstance(events, dict) else events):
        scheduler_methods[event] = resolves(event)


def tool_definition(tool):
    """`_ensure_tool`'s inputs: the import path an installed app exports the tool under, and its
    definition (frappe:frappe/flow/lib/agent.py:173-184,223-238)."""
    owner = tool.func.__module__
    exported = next(
        (f"{owner}.{k}" for k, v in vars(importlib.import_module(owner)).items() if v is tool),
        None,
    )
    if exported is None or owner.split(".", 1)[0] != app:
        raise ValueError(f"Tool {tool.name} must be exported as a module-level attribute")
    return {
        "import_path": exported,
        "name": tool.name,
        "description": tool.description,
        "requires_confirmation": int(tool.requires_confirmation is not False),
        "background": int(tool.background is True),
    }


flow_tools = []
for path in hooks.get("flow_tools") or []:
    try:
        module_name, _, attr = path.rpartition(".")
        tool = getattr(importlib.import_module(module_name), attr)
        flow_tools.append({"path": path, **tool_definition(tool)})
    except Exception as e:
        flow_tools.append({"path": path, "skipped": f"{type(e).__name__}: {e}"})

builtin_tools = []
if app == "frappe":
    from frappe.flow.tools.builtins import BUILTIN_TOOLS

    builtin_tools = [tool_definition(tool) for tool in BUILTIN_TOOLS]

from frappe.studio.utils import get_exported_app_folders, get_studio_folder

studio_apps = [str(f) for f in get_exported_app_folders(get_studio_folder(app))]

skills = []
folder = os.path.join(apps_dir, app, "skills")
if os.path.isdir(folder):
    from flow_harness.session.skills import list_skill_files, load_skill

    from frappe.flow.doctype.flow_skill.flow_skill import _FRONTMATTER_RE

    paths, truncated = list_skill_files(folder)
    if truncated:
        raise SystemExit(f"{folder}: too many entries; the skills would be skipped, which is not ported")
    for path in paths:
        name = f"{app}/{os.path.basename(os.path.dirname(path))}"
        try:
            skill = load_skill(path)
            with open(path, encoding="utf-8") as file:
                instructions = _FRONTMATTER_RE.sub("", file.read(), count=1).strip()
        except ValueError as e:
            skills.append({"name": name, "skipped": str(e)})
            continue
        skills.append({"name": name, "description": skill.description, "instructions": instructions})

version = getattr(importlib.import_module(app), "__version__", "0.0.1")
print(
    json.dumps(
        {
            "hooks": hooks,
            "version": version,
            "scheduler_methods": scheduler_methods,
            "flow_tools": flow_tools,
            "builtin_tools": builtin_tools,
            "studio_apps": studio_apps,
            "skills": skills,
        }
    )
)
