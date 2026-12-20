"""`frappe.utils.bench_helper`, the entry point Bench runs for framework commands.

Only the site choice is here (BOT-05) and the `version` command (ARC-02). Every other command
fails visibly: RFrappe does not have `frappe.commands` yet.
"""

import json
import os
import subprocess
import sys
from textwrap import dedent

import frappe
from frappe import _core


def get_sites(site_arg):
	"""`--site`, `all`, `$FRAPPE_SITE`, then `default_site`
	(frappe:frappe/utils/bench_helper.py:112-132)."""
	if site_arg == "all":
		return frappe.utils.get_sites()
	if site_arg:
		return [site_arg]
	if env_site := os.environ.get("FRAPPE_SITE"):
		return [env_site]
	default_site = frappe.get_conf().default_site
	if default_site and not isinstance(default_site, str):
		return [default_site]
	currentsite = frappe.read_file("currentsite.txt")
	kind, value = _core.command_sites(None, None, default_site or None, currentsite)
	if kind == "one":
		return [value]
	if value is not None:
		_secho_red(
			dedent(
				f"""
			WARNING: currentsite.txt is not supported anymore for setting default site. Use following command to set it as default site.
			$ bench use {value}"""
			)
		)
	return []


def _secho_red(message):
	"""`click.secho(message, fg="red")`: colour only on a terminal."""
	if sys.stdout.isatty():
		message = f"\x1b[31m{message}\x1b[0m"
	print(message)


def _app_branch(app):
	"""frappe:frappe/utils/change_log.py:150-165."""
	try:
		result = subprocess.check_output(
			["git", "-C", f"../apps/{app}", "rev-parse", "--abbrev-ref", "HEAD"],
			stdin=subprocess.DEVNULL,
			stderr=subprocess.DEVNULL,
		)
		return result.decode("utf-8", "ignore").strip()
	except Exception:
		return ""


def _app_commit(app):
	"""`git.Repo(get_app_source_path(app)).head.object.hexsha[:7]`, empty when that folder is not a
	repository's top level (frappe:frappe/commands/utils.py:1001-1004)."""
	source = frappe.get_app_source_path(app)
	if not os.path.exists(os.path.join(source, ".git")):
		return ""
	result = subprocess.check_output(["git", "-C", source, "rev-parse", "HEAD"], stderr=subprocess.DEVNULL)
	return result.decode().strip()[:7]


def version(output="plain"):
	"""`bench version` (frappe:frappe/commands/utils.py:975-1023). The `frappe` row reports the
	compatibility target; the replacement build is reported by `frappe._core.build_info()`."""
	frappe.init("")
	data = []
	for app in sorted(frappe.get_all_apps()):
		module = frappe.get_module(app)
		app_hooks = frappe.get_module(app + ".hooks")
		info = frappe._dict()
		info.commit = _app_commit(app)
		info.app = app
		info.branch = _app_branch(app)
		info.version = getattr(app_hooks, f"{info.branch}_version", None) or module.__version__
		data.append(info)
	if output == "legacy":
		for info in data:
			print(f"{info.app} {info.version}")
	elif output == "plain":
		for info in data:
			print(f"{info.app} {info.version} {info.branch} ({info.commit})")
	elif output == "json":
		print(json.dumps(data, indent=4))
	else:
		raise NotImplementedError(f"bench version --format {output} is not implemented in RFrappe")


def main(argv=None):
	argv = list(sys.argv[1:] if argv is None else argv)
	if argv[:1] == ["frappe"]:
		argv = argv[1:]
	if argv[:1] == ["version"]:
		rest = argv[1:]
		output = "plain"
		if rest[:1] in (["-f"], ["--format"]) and len(rest) == 2:
			output = rest[1]
		elif rest:
			sys.exit(f"RFrappe: unsupported arguments for version: {' '.join(rest)}")
		return version(output)
	if argv[:1] == ["worker"]:
		return worker(argv[1:])
	sys.exit(f"RFrappe: the framework command {' '.join(argv) or '(none)'} is not implemented yet")


def worker(args):
	"""`bench worker [--queue Q] [--quiet] [--burst]` (frappe:frappe/commands/scheduler.py:195-211);
	the other options are not built."""
	queue, quiet, burst = None, False, False
	rest = list(args)
	while rest:
		arg = rest.pop(0)
		if arg == "--queue" and rest:
			queue = rest.pop(0)
		elif arg.startswith("--queue="):
			queue = arg.split("=", 1)[1]
		elif arg == "--quiet":
			quiet = True
		elif arg == "--burst":
			burst = True
		else:
			sys.exit(f"RFrappe: unsupported arguments for worker: {arg}")
	frappe.init("")
	from frappe.utils.background_jobs import start_worker

	start_worker(queue, quiet=quiet, burst=burst)


if __name__ == "__main__":
	main()
