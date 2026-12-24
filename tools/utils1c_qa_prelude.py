# QA's batch 1c harness helpers (internal/qa1c-cases.md in Rbench, every block named PRELUDE_1C, in order),
# verbatim but for the lines marked "Changed:"; exec'd as part of tools/utils1c_corpus.py's PRELUDE.
# PRELUDE_1C: exec'd after desk5b's prelude or 1b's. It repeats the helpers it shares with 1b.
import os
import re
import tempfile
from unittest.mock import patch as patch_

PLAIN1, ORDER1 = ("M5 Plain Doc", "q5b-p1"), ("M5 Order", "O-10")
TPL = "qa_m5/templates/qa1c/"


def must(cond, what):
	"""The case reached the code it names (as in 1b). Never used for the result being compared."""
	assert cond, what
	return True


def cut(text):
	"""A Python traceback cut to its last line: files and line numbers are each side's own."""
	def last(m):
		lines = [x for x in m.group(0).split("\n") if x and x[0] not in " \t"]
		return "<traceback> " + lines[-1]
	return re.sub(r"Traceback \(most recent call last\):.*?(?=\s*</pre>|\Z)", last, text, flags=re.S)


def rerr(fn):
	"""[result, or the exception as [class, its bases up to Exception, args]], then what it added to the message log
	(title, text, indicator), tracebacks cut. The log is emptied, so the harness compares only this."""
	n = len(frappe.local.message_log)
	try:
		r = fn()
	except NotImplementedError:
		raise  # not built yet: the harness must see it, not compare it
	except Exception as e:
		names = [c.__name__ for c in type(e).__mro__]
		r = ["raised", type(e).__module__ + "." + type(e).__qualname__, names[:names.index("Exception")], [cut(a) if isinstance(a, str) else a for a in e.args]]
	msgs = [[m.get("title"), cut(m["message"]) if isinstance(m.get("message"), str) else m.get("message"), m.get("indicator")] for m in frappe.local.message_log[n:]]
	del frappe.local.message_log[n:]
	return [r, msgs]


def new_jenv():
	"""A new request, as far as templates can tell."""
	frappe.local.jenv_restricted = frappe.local.jenv_unrestricted = None


def render(template, context=None, **kw):
	return rerr(lambda: frappe.render_template(template, context, **kw))


def tb(fn):
	"""fn with the error text shown to System Users, as a developer's site has it."""
	return with_setting("allow_error_traceback", 1, fn)


def common_conf(**extra):
	"""Keys of common_site_config.json for one case, in this process only. The file is never written."""
	real = dict(frappe.get_common_site_config(cached=True))
	return patch_("frappe.get_common_site_config", lambda *a, **k: frappe._dict({**real, **extra}))


def script(code, _globals=None, _locals=None, **kw):
	"""safe_exec with server scripts on. Returns rerr's shape, holding the locals the script left."""
	from frappe.utils.safe_exec import safe_exec
	box = {} if _locals is None else _locals
	def run():
		safe_exec(code, _globals, box, **kw)
		return {k: v for k, v in box.items() if not k.startswith("_")}
	with common_conf(server_script_enabled=1):
		return rerr(run)


def ev(code, *a, **kw):
	return rerr(lambda: frappe.safe_eval(code, *a, **kw))


def code1():
	"""The row every write case aims at, as the database holds it now."""
	return frappe.db.sql("select code from `tabM5 Plain Doc` where name='q5b-p1'")[0][0]


def with_conf(values, fn):
	"""Site config keys for one case, in this process only, then put back (1b)."""
	conf, gone = frappe.local.conf, object()
	old = {k: conf.get(k, gone) for k in values}
	conf.update(values)
	try:
		return out(fn)
	finally:
		for k, v in old.items():
			if v is gone:
				conf.pop(k, None)
			else:
				conf[k] = v


# PRELUDE_1C continued: files
def disk():
	"""Every file directly under the site's two files folders, as (folder, name)."""
	r = set()
	for private in (0, 1):
		base = frappe.utils.get_files_path(is_private=private)
		if os.path.isdir(base):
			r |= {("private" if private else "public", n) for n in os.listdir(base) if os.path.isfile(os.path.join(base, n))}
	return r


def frow(f):
	"""What a File holds, without its name. The URL is split: desk5b's normalise hides whatever follows /private/files/."""
	if f is None or isinstance(f, (str, int, dict)):
		return f
	return [f.doctype, f.file_name, (f.file_url or "").split("/"), f.is_private, f.file_size, f.folder, f.attached_to_doctype, f.attached_to_name, f.attached_to_field, f.file_type, f.content_hash]


def on_disk(fn, **put):
	"""[fn's result as rerr gives it, [folder, name, size] of each file it added, files it removed, files still there after a rollback].
	put: files to make first, {"public/x": bytes}. Whatever is there at the end and was not at the start is deleted."""
	start = disk()
	path = lambda k, n: os.path.join(frappe.utils.get_files_path(is_private=int(k == "private")), n)
	try:
		for where, data in put.get("put", {}).items():
			with open(path(*where.split("/", 1)), "wb") as f:
				f.write(data)
		before = disk()
		r = rerr(fn)
		now = disk()
		added, gone = [[k, n, os.path.getsize(path(k, n))] for k, n in sorted(now - before)], sorted(before - now)
		frappe.db.rollback()
		return [r, added, gone, sorted(disk() - before)]
	finally:
		for k, n in disk() - start:
			os.remove(path(k, n))


# 8 x 8 grey pixels with an EXIF block (ImageDescription "qa1c")
QA1C_JPG = "/9j/4AAQSkZJRgABAQAAAQABAAD/4QAoRXhpZgAATU0AKgAAAAgAAQEOAAIAAAAFAAAAGgAAAABxYTFjAAD/2wBDABsSFBcUERsXFhceHBsgKEIrKCUlKFE6PTBCYFVlZF9VXVtqeJmBanGQc1tdhbWGkJ6jq62rZ4C8ybqmx5moq6T/wAALCAAIAAgBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP//Z"


def sql_file(name, url, private, owner="Administrator", **kw):
	"""A File row by SQL: no controller, no disk."""
	d = {"name": name, "owner": owner, "modified_by": owner, "creation": "2026-12-20 10:00:00", "modified": "2026-12-20 10:00:00", "file_name": url.split("/")[-1], "file_url": url, "is_private": private, "folder": "Home", "docstatus": 0} | kw
	frappe.db.sql("insert into tabFile ({}) values ({})".format(", ".join(d), ", ".join(["%s"] * len(d))), list(d.values()))


# PRELUDE_1C continued: oauth, pdf, print
def social(name="qa1c", secret="qa1c-made-up-secret", **kw):
	"""A Social Login Key by SQL, with made-up values, inside the case's transaction."""
	from frappe.utils.password import set_encrypted_password
	d = {"name": name, "provider_name": name, "enable_social_login": 1, "client_id": "qa1c-client", "base_url": "https://id.example", "authorize_url": "https://id.example/authorize", "access_token_url": "https://id.example/token", "redirect_url": "/api/method/qa1c", "api_endpoint": "https://id.example/me", "custom_base_url": 0, "auth_url_data": '{"scope": "openid", "response_type": "code"}'} | kw
	frappe.db.sql("insert into `tabSocial Login Key` ({}) values ({})".format(", ".join(d), ", ".join(["%s"] * len(d))), list(d.values()))
	if secret:
		set_encrypted_password("Social Login Key", name, secret, "client_secret")


def authorize(provider, redirect_to, secret="qa1c-made-up-secret"):
	"""get_oauth2_authorize_url: the URL with its state masked, and what Redis holds for that state. The key is removed."""
	from urllib.parse import parse_qsl, urlsplit
	from frappe.utils.oauth import get_oauth2_authorize_url
	url = get_oauth2_authorize_url(provider, redirect_to)
	state = dict(parse_qsl(urlsplit(url).query)).get("state") or ""
	key = f"frappe_oauth_login:{state}"
	r = [url.replace(state, "<state>") if state else url, bool(re.fullmatch("[0-9a-f]{32}", state)), frappe.cache.get_value(key), 0 < frappe.cache.ttl(frappe.cache.make_key(key)) <= 600, secret in url]
	frappe.cache.delete_keys("frappe_oauth_login:")  # a fixed state in auth_url_data leaves the made one behind
	return r


def _no_browser(*a, **k):
	raise AssertionError("this case reached the Chrome path, which downloads a browser: name wkhtmltopdf")


# Closed for the whole corpus, before the first case. m5a's Print Settings say "chrome": without this, one print call
# that does not name another generator makes stock download 108 MB and start it. Nothing here is needed by a case.
for _mod, _names in (("frappe.utils.print_utils", ("download_chromium", "find_or_download_chromium_executable", "setup_chromium")),
	("frappe.utils.pdf_generator.chrome_pdf_generator", ("find_or_download_chromium_executable",)), ("frappe.utils.pdf", ("get_chrome_pdf", "get_plutoprint_pdf"))):
	try:
		_mod = __import__(_mod, fromlist=["x"])
	except ImportError:
		continue  # not on this side
	for _name in _names:
		if hasattr(_mod, _name):
			setattr(_mod, _name, _no_browser)


STUB = '''#!{python} -IS
import json, os, sys
a, env = sys.argv[1:], os.environ
if a == ["--version"]:
	print(env.get("QA1C_VERSION", "wkhtmltopdf 0.12.6 (with patched qt)"))
	sys.exit()
files = {{k: open(a[a.index(k) + 1], encoding="utf-8").read() for k in ("--header-html", "--footer-html", "--cookie-jar") if k in a}}
with open(env["QA1C_OUT"], "a") as f:
	f.write(json.dumps([a, sys.stdin.buffer.read().decode(), files]) + "\\n")
sys.stderr.write(env.get("QA1C_STDERR", ""))
if not env.get("QA1C_NOPDF"):
	sys.stdout.buffer.write(open(env["QA1C_PDF"], "rb").read())
sys.exit(int(env.get("QA1C_EXIT", "0")))
'''


def small_pdf(pages=1):
	"""A valid PDF with uncompressed text on each page."""
	kids = " ".join(f"{3 + 2 * i} 0 R" for i in range(pages))
	font = 3 + 2 * pages
	objs = ["<< /Type /Catalog /Pages 2 0 R >>", f"<< /Type /Pages /Kids [{kids}] /Count {pages} >>"]
	for i in range(pages):
		text = f"BT /F1 12 Tf 20 100 Td (qa1c page {i + 1}) Tj ET"
		objs += [f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 {200 + i}] /Contents {4 + 2 * i} 0 R /Resources << /Font << /F1 {font} 0 R >> >> >>", f"<< /Length {len(text)} >>\nstream\n{text}\nendstream"]
	objs.append("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
	data, at = "%PDF-1.4\n", []
	for i, o in enumerate(objs, 1):
		at.append(len(data))
		data += f"{i} 0 obj\n{o}\nendobj\n"
	xref = len(data)
	data += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n" + "".join(f"{p:010d} 00000 n \n" for p in at)
	return (data + f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").encode()


def pdf_facts(data):
	"""What can honestly be compared of a PDF two different libraries wrote: pages, sizes, encryption, the text the renderer put there."""
	if not isinstance(data, (bytes, bytearray)):
		return data
	sizes = [[float(x) for x in m.split()] for m in re.findall(rb"/MediaBox\s*\[([^\]]*)\]", data)]
	return [bytes(data[:5]), len(re.findall(rb"/Type\s*/Page(?![s\w])", data)), sorted(sizes), b"/Encrypt" in data, sorted(re.findall(rb"\((qa1c page \d+)\)", data))]


def wk(fn, pages=1, path=True, **env):
	"""fn with a stand-in for wkhtmltopdf first on PATH: [fn's result, the runs it saw, /tmp files left behind].
	A run is [options as sorted [name, value] pairs, are the last two arguments "- -", the HTML on stdin, header/footer/cookie files].
	Random /tmp names and the session id are masked here, in the helper, and nowhere else."""
	d = tempfile.mkdtemp(prefix="qa1c-wk-")
	tmp = {n for n in os.listdir("/tmp") if n.startswith("frappe-pdf-") or n.endswith(".jar")}
	def write(name, data):
		with open(os.path.join(d, name), "wb") as f:
			f.write(data)
	import sys
	write("wkhtmltopdf", STUB.format(python=sys.executable).encode())
	os.chmod(os.path.join(d, "wkhtmltopdf"), 0o755)
	write("small.pdf", small_pdf(pages))
	write("out", b"")
	env = {"QA1C_" + k: str(v) for k, v in env.items()} | {"QA1C_OUT": d + "/out", "QA1C_PDF": d + "/small.pdf", "PATH": d + os.pathsep + os.environ["PATH"] if path else "/usr/bin:/bin"}
	def forget():
		frappe.cache.delete_value("wkhtmltopdf_version")
	sid = getattr(frappe.session, "sid", None)
	mask = lambda s: re.sub(r"/tmp/(frappe-pdf-)?[0-9a-f]{20,64}\.(html|jar)", r"/tmp/\1<hash>.\2", s.replace(sid, "<sid>") if sid else s)
	forget()
	try:
		with patch_.dict(os.environ, env):
			r = rerr(fn)
		r[0] = pdf_facts(r[0])
		runs = []
		for line in open(d + "/out"):
			a, html, files = json.loads(line)
			pairs, i = [], 0
			while i < len(a) - 2:  # a switch stands alone, any other option takes the next argument, whatever it looks like: as wkhtmltopdf reads them
				value = None if re.match("--(disable-|enable-|no-|background$|images$|quiet$|print-media-type$)", a[i]) or i + 1 == len(a) - 2 else a[i + 1]
				pairs.append([a[i], value if value is None else mask(value)])
				i += 1 if value is None else 2
			runs.append([sorted(pairs, key=str), a[-2:] == ["-", "-"], mask(html), {k: mask(v) for k, v in files.items()}, [a.index(k) if k in a else None for k in ("--enable-local-file-access", "--disable-local-file-access")]])
		return [r, runs, sorted(re.sub("[0-9a-f]{20,}", "<hash>", n) for n in os.listdir("/tmp") if (n.startswith("frappe-pdf-") or n.endswith(".jar")) and n not in tmp)]
	finally:
		forget()
		for n in os.listdir(d):
			os.remove(os.path.join(d, n))
		os.rmdir(d)


def real(fn):
	"""fn with the real wkhtmltopdf, which must be installed: [facts of the PDF as pypdf reads it, messages], or the error.
	Without it the case stops here with a harness error. It never fetches one, and it never falls back to the stand-in."""
	import shutil
	import subprocess
	must(shutil.which("wkhtmltopdf"), "NO RENDERER: wkhtmltopdf is not installed on this bench, so this case was not compared")
	frappe.cache.delete_value("wkhtmltopdf_version")
	must("with patched qt" in subprocess.run(["wkhtmltopdf", "--version"], capture_output=True, text=True).stdout, "NO RENDERER: this wkhtmltopdf has no patched Qt, which headers and footers need")
	r = rerr(fn)
	if isinstance(r[0], (bytes, bytearray)):
		r[0] = read_pdf(r[0])
	return r


READER = """import io, json, sys
from pypdf import PdfReader
r = PdfReader(io.BytesIO(sys.stdin.buffer.read()))
locked = r.is_encrypted
if locked: r.decrypt(sys.argv[1])
print(json.dumps([locked, [[[round(float(x)) for x in p.mediabox], p.get("/Rotate"), " ".join(p.extract_text().split()), len(p.images)] for p in r.pages]]))
"""


def read_pdf(data, password=""):
	"""One reader for both sides: stock's own pypdf, in its own process. [encrypted, [[size, rotation, text, images] of each page]]"""
	import subprocess
	done = subprocess.run([os.environ.get("QA1C_PYPDF", "/benches/m5/b/env/bin/python"), "-I", "-B", "-c", READER, password], input=bytes(data), capture_output=True, cwd="/")
	must(done.returncode == 0, "pypdf reads it: " + done.stderr.decode()[-200:])
	return json.loads(done.stdout)


def listener(fn):
	"""fn(port) while a small server on 127.0.0.1 counts requests: [fn's result, the paths asked for]."""
	import threading
	from http.server import BaseHTTPRequestHandler, HTTPServer
	hits = []
	class H(BaseHTTPRequestHandler):
		def do_GET(self):
			hits.append(self.path)
			self.send_response(200)
			self.end_headers()
			self.wfile.write(b"<p>QA1CREACHED</p>")
		def log_message(self, *a):
			pass
	srv = HTTPServer(("127.0.0.1", 0), H)
	threading.Thread(target=srv.serve_forever, daemon=True).start()
	try:
		return [fn(srv.server_port), sorted(set(hits))]
	finally:
		srv.shutdown()
		srv.server_close()


def opts(r):
	"""The options of the only run, as a dict; repeated ones as a list."""
	o = {}
	for k, v in r[1][0][0]:
		o.setdefault(k, []).append(v)
	return {k: v[0] if len(v) == 1 else v for k, v in o.items()}


def with_request(fn, **kw):
	"""fn with a werkzeug request on frappe.local, taken off again."""
	from frappe.utils import set_request
	set_request(**({"method": "GET", "path": "/"} | kw))
	try:
		return fn()
	finally:
		if hasattr(frappe.local, "request"):
			del frappe.local.request


def access_log():
	"""Deferred Access Log rows (access_log.py:74-75 puts them in Redis, not in the database). The queue is emptied."""
	r = []
	for key in ("insert_queue_for_Access Log",):
		for row in frappe.cache.lrange(key, 0, -1):
			d = json.loads(row)
			r += [{k: x.get(k) for k in ("user", "export_from", "reference_document", "file_type", "method", "page")} for x in (d if isinstance(d, list) else [d])]
		frappe.cache.delete_value(key)
	return r


def pdf_response():
	r = frappe.local.response
	got = [r.get("filename"), r.get("type"), pdf_facts(r.get("filecontent"))]
	for k in ("filename", "type", "filecontent"):
		r.pop(k, None)
	return got


def page(route, user=None, **form):
	"""get_html_for_route, reduced to what a page says: title, the fixture's marks, headings. The HTML itself holds a CSRF token and build hashes."""
	from werkzeug.datastructures import Headers
	from frappe.utils import get_html_for_route
	old, frappe.local.response_headers = getattr(frappe.local, "response_headers", None), Headers()
	def go():
		frappe.local.form_dict = frappe._dict(form)
		html = get_html_for_route(route)
		title = re.search(r"<title>\s*(.*?)\s*</title>", html, re.S)
		return [type(html).__name__, title and title.group(1), re.findall(r"qa1c\[(.*?)\]", html), re.findall(r"<h1[^>]*>\s*([^<]*?)\s*</h1>", html), len(html) > 0]
	try:
		return rerr(lambda: as_user(user, go) if user else go())
	finally:
		if hasattr(frappe.local, "request"):
			del frappe.local.request
		frappe.local.response_headers = old
		frappe.local.response.pop("from_cache", None)
		frappe.cache.delete_value("website_404")
		frappe.cache.delete_keys("website_page::")
		frappe.flags.redirect_location = ""
