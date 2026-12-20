"""BOT-05 regression probes for the site context (decision 0004). The comparison with stock is
tools/bot05-context; these keep the basics from drifting."""

import json
import threading

import pytest

import frappe
from frappe.exceptions import IncorrectSitePath


@pytest.fixture
def sites(tmp_path):
	(tmp_path / "apps.txt").write_text("frappe\n")
	(tmp_path / "common_site_config.json").write_text(json.dumps({"lang": "fr", "shared": 1}))
	for name, conf in {"a.localhost": {"db_name": "a", "lang": "de"}, "b.localhost": {"db_name": "b"}}.items():
		(tmp_path / name).mkdir()
		(tmp_path / name / "site_config.json").write_text(json.dumps(conf))
	yield str(tmp_path)
	frappe.destroy()


def test_bot05_site_settings_beat_common_ones(sites):
	frappe.init("a.localhost", sites_path=sites)
	assert (frappe.conf.lang, frappe.conf.shared, frappe.local.lang) == ("de", 1, "de")
	assert frappe.conf.db_user == "a" and frappe.conf.db_port == 3306
	frappe.init("b.localhost", sites_path=sites, force=True)
	assert (frappe.local.site, frappe.conf.lang, frappe.conf.db_name) == ("b.localhost", "fr", "b")


def test_bot05_init_returns_early_unless_forced(sites):
	frappe.init("a.localhost", sites_path=sites)
	frappe.init("b.localhost", sites_path=sites)
	assert frappe.local.site == "a.localhost"


def test_bot05_failed_setup_then_another_site_is_clean(sites):
	frappe.init("a.localhost", sites_path=sites)
	frappe.local.left_behind = True
	with pytest.raises(IncorrectSitePath):
		frappe.init("missing.localhost", sites_path=sites, force=True)
	frappe.init("b.localhost", sites_path=sites, force=True)
	assert not hasattr(frappe.local, "left_behind")
	assert frappe.local.site == "b.localhost" and frappe.local.initialised


def test_bot05_set_user_resets_per_user_state(sites):
	frappe.init("a.localhost", sites_path=sites)
	frappe.local.cache["x"] = 1
	frappe.local.role_permissions["y"] = 2
	frappe.set_user("someone@example.com")
	assert frappe.session.user == frappe.session.sid == "someone@example.com"
	assert frappe.local.cache == {} and frappe.local.role_permissions == {}


def test_bot05_destroy_releases_everything(sites):
	frappe.init("a.localhost", sites_path=sites)
	frappe.destroy()
	assert list(frappe.local) == []
	assert not frappe.conf
	with pytest.raises(RuntimeError, match="object is not bound"):
		frappe.conf.lang  # noqa: B018


def test_bot05_each_thread_has_its_own_context(sites):
	frappe.init("a.localhost", sites_path=sites)
	seen = {}

	def other():
		frappe.init("b.localhost", sites_path=sites)
		seen["site"] = frappe.local.site
		frappe.destroy()

	t = threading.Thread(target=other)
	t.start()
	t.join()
	assert seen["site"] == "b.localhost" and frappe.local.site == "a.localhost"


def test_bot05_invalid_name_is_refused(sites):
	with pytest.raises(ValueError, match="Invalid site name `a/b`"):
		frappe.init("a/b", sites_path=sites)


def test_arc02_version_is_the_target_and_build_is_apart():
	info = frappe.build_info()
	assert frappe.__version__ == info["compatibility_target"] == "16.66.0"
	assert info["implementation"] == "RFrappe" and info["build"] != frappe.__version__


def test_arc04_python_that_traces_inside_a_traced_rust_step_does_not_panic(sites, monkeypatch):
	"""ARC-04: `init_request` builds a trace line by reading `frappe.local.conf` (Python). If that
	Python reads or restarts the trace, the Rust record must not be borrowed at the time."""
	from werkzeug.test import EnvironBuilder
	from werkzeug.wrappers import Request

	import frappe.app
	from frappe import _core

	seen = []

	class TracingConf(frappe._dict):
		def get(self, key, default=None):
			if key == "db_name":
				seen.append(len(_core.trace()))
				_core.set_trace(True)
			return super().get(key, default)

	import frappe.config

	real = frappe.config.get_site_config
	monkeypatch.setattr(frappe.config, "get_site_config", lambda *a, **k: TracingConf(real(*a, **k)))
	monkeypatch.setattr(frappe.app, "_sites_path", sites)
	monkeypatch.setattr(frappe, "connect", lambda *a, **k: None)
	monkeypatch.setattr(frappe, "_installed_apps_for_module_map", lambda: ["frappe"])  # no database here
	request = Request(EnvironBuilder(path="/api/method/ping", headers={"Host": "a.localhost"}).get_environ())
	_core.clear_trace()
	_core.set_trace(True)
	try:
		_core.init_request(request)
	except Exception as e:
		seen.append(repr(e)[:200])
		# No database here: what follows connect fails. A Rust panic (a RefCell borrowed twice)
		# is a BaseException, not an Exception, so it is not caught.
		pass
	finally:
		_core.set_trace(False)
	assert seen, "the conf read inside the trace line did not run"
	assert any("frappe.connect" in line for line in _core.trace()), (seen, _core.trace())
	_core.clear_trace()
