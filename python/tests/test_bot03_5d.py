"""BOT-03 batch 5d: what the comparison with stock (tools/desk5d_corpus.py) cannot show, on the
throwaway site of the G1 probes. None of it is a comparison against the reference (SRS QA-04)."""

import threading
from types import SimpleNamespace

import pytest

import frappe
from frappe import _core
from frappe.core.doctype.report import report as report_module


class Timer:
	"""threading.Timer that never fires and tells what was done with it."""

	made = []

	def __init__(self, interval, function, args=None, kwargs=None):
		self.given = (interval, function, kwargs)
		self.calls = []
		Timer.made.append(self)

	def start(self):
		self.calls.append("start")

	def cancel(self):
		self.calls.append("cancel")


@pytest.fixture
def timers(monkeypatch):
	Timer.made = []
	monkeypatch.setattr(report_module, "threading", SimpleNamespace(Timer=Timer))
	return Timer.made


def script_report(execute, **more):
	"""What Report.execute_script_report reads of a report."""
	fields = {"name": "R", "is_standard": "Yes", "snapshot_report": 0, "prepared_report": 0, "disable_prepared_report_automation": 0}
	return SimpleNamespace(**fields | more, execute_module=execute, execute_script=execute, execute_snapshot_report=execute)


class Stop(BaseException):
	pass


@pytest.mark.parametrize("error", [None, ValueError, NotImplementedError, Stop, SystemExit, KeyboardInterrupt])
def test_bot03_5d_the_timer_is_cancelled_on_every_way_out(ctx, timers, error):
	"""Decision 0009, A: a report that raises leaves no timer that would switch it to prepared later."""
	seen = []

	def execute(filters):
		seen.append(list(timers[0].calls))
		if error:
			raise error("no")
		return [], []

	if error:
		with pytest.raises(error):
			_core.report_execute_script_report(script_report(execute), {})
	else:
		assert _core.report_execute_script_report(script_report(execute), {}) == ([], [])
	assert seen == [["start"]]
	(timer,) = timers
	assert timer.calls == ["start", "cancel"]
	assert timer.given == (15, report_module.enable_prepared_report, {"report": "R", "site": frappe.local.site})


@pytest.mark.parametrize("off", ["prepared_report", "disable_prepared_report_automation"])
def test_bot03_5d_no_timer_when_it_has_nothing_to_do(ctx, timers, off):
	_core.report_execute_script_report(script_report(lambda filters: ([], []), **{off: 1}), {})
	assert timers == []


def test_bot03_5d_a_real_timer_ends_with_the_report(ctx):
	"""The same with threading.Timer itself: cancelled, its thread is gone, not only silent."""
	started = []

	def execute(filters):
		started.extend(t for t in threading.enumerate() if isinstance(t, threading.Timer))
		raise ValueError("no")

	with pytest.raises(ValueError):
		_core.report_execute_script_report(script_report(execute), {})
	(timer,) = started
	timer.join(5)
	assert not timer.is_alive()


def test_bot03_5d_what_is_not_built_reaches_the_caller(ctx, monkeypatch):
	"""A NotImplementedError inside a report is never turned into an empty one: `get_attr` of a module that
	is not there is refused with the name of the report's module (decision 0009, B)."""
	report = SimpleNamespace(name="Website Analytics", module="Website", ref_doctype="Web Page View")
	with pytest.raises(NotImplementedError, match="website_analytics"):
		_core.report_get_module_method(report, "execute")
	with pytest.raises(Exception, match="Unknown report method"):
		_core.report_get_module_method(report, "delete_all")
