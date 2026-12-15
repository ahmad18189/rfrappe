"""ARC-05, unrecoverable half, under a pre-fork server with --preload (decision 0001)."""

import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request

import pytest


def free_port():
	with socket.socket() as probe:
		probe.bind(("127.0.0.1", 0))
		return probe.getsockname()[1]


@pytest.fixture
def server(site, observer):
	port = free_port()
	process = subprocess.Popen(
		[
			sys.executable, "-m", "gunicorn", "--preload", "-w", "1",
			"-b", f"127.0.0.1:{port}", "--chdir", os.path.dirname(__file__),
			"wsgi_probe:application",
		],
		env=os.environ | {"PROBE_SITE": site.name, "PROBE_SITES_PATH": site.sites_path},
		stdout=subprocess.DEVNULL,
		stderr=subprocess.DEVNULL,
	)
	base = f"http://127.0.0.1:{port}"

	def call(path, method="GET"):
		request = urllib.request.Request(base + path, method=method)
		with urllib.request.urlopen(request, timeout=10) as response:
			return response.read().decode().split()

	for _ in range(100):
		try:
			call("/pid")
			break
		except OSError:
			time.sleep(0.1)
	else:
		process.kill()
		pytest.fail("gunicorn did not start")
	yield call
	process.terminate()
	process.wait(10)


def test_aborted_worker_is_replaced_and_next_request_is_clean(server, observer):
	first_pid, _ = server("/pid")

	with pytest.raises((urllib.error.URLError, ConnectionError, OSError)):
		server("/abort")

	for _ in range(100):
		try:
			second_pid, _ = server("/pid")
			break
		except OSError:
			time.sleep(0.1)
	else:
		pytest.fail("no worker came back")

	assert second_pid != first_pid
	server("/insert?name=after-crash", method="POST")
	assert observer.query("select name from `tabProbe Parent`") == (("after-crash",),)


def test_get_rolls_back_and_post_commits(server, observer):
	server("/insert?name=read-only", method="GET")
	assert observer.count("tabProbe Parent") == 0
	server("/insert?name=written", method="POST")
	assert observer.query("select name from `tabProbe Parent`") == (("written",),)
