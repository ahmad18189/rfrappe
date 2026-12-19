"""BOT-04's pass condition over HTTP, the same steps on each site: Guest's restrictions, sign
in, complete setup, reload, sign in again; the setup flow must not repeat. The Administrator
password is read from a file and never printed. Prints one JSON line of outcomes per site."""
import http.cookiejar, json, os, sys, urllib.error, urllib.parse, urllib.request

BASE = "http://127.0.0.1:8000"
PASSWORD = open("/benches/.admin-pw").read().rstrip("\r\n")


class NoRedirect(urllib.request.HTTPRedirectHandler):
	def redirect_request(self, *a, **k):
		return None


def client():
	jar = http.cookiejar.CookieJar()
	return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar), NoRedirect())


def call(opener, site, path, data=None):
	body = urllib.parse.urlencode(data).encode() if data is not None else None
	req = urllib.request.Request(BASE + path, data=body, headers={"Host": site, "Accept": "application/json"})
	try:
		r = opener.open(req, timeout=120)
		status, headers, text = r.status, r.headers, r.read().decode()
	except urllib.error.HTTPError as e:
		status, headers, text = e.code, e.headers, e.read().decode()
	try:
		payload = json.loads(text)
	except ValueError:
		payload = None
	return status, headers.get("Location"), payload, text


def outcome(opener, site, path):
	status, location, payload, _ = call(opener, site, path)
	return {"status": status, "location": location}


def message(opener, site, path, data=None):
	status, _, payload, text = call(opener, site, path, data)
	msg = payload.get("message") if isinstance(payload, dict) else None
	return {"status": status, "message": msg if isinstance(msg, (str, int, bool, type(None))) else type(msg).__name__,
		"exc_type": payload.get("exc_type") if isinstance(payload, dict) else None}


def setting(opener, site, doctype, field):
	_, _, payload, _ = call(opener, site, "/api/method/frappe.client.get_single_value?" + urllib.parse.urlencode({"doctype": doctype, "field": field}))
	return (payload or {}).get("message")


site = sys.argv[1]
out = {}
guest = client()
out["guest who am i"] = message(guest, site, "/api/method/frappe.auth.get_logged_user")
out["guest lists users"] = message(guest, site, "/api/resource/User")
out["guest opens /app"] = outcome(guest, site, "/app")
out["guest opens /login"] = outcome(guest, site, "/login")
admin = client()
out["sign in"] = message(admin, site, "/api/method/login", {"usr": "Administrator", "pwd": PASSWORD})
out["who am i"] = message(admin, site, "/api/method/frappe.auth.get_logged_user")
out["/app before setup"] = outcome(admin, site, "/app")
out["setup_complete before"] = setting(admin, site, "System Settings", "setup_complete")
args = {"language": "English", "country": "Egypt", "timezone": "Africa/Cairo", "currency": "EGP",
	"full_name": "G1 Tester", "email": "g1-tester@example.com"}
out["complete setup"] = message(admin, site, "/api/method/frappe.desk.page.setup_wizard.setup_wizard.setup_complete", {"args": json.dumps(args)})
again = client()
out["sign in again"] = message(again, site, "/api/method/login", {"usr": "Administrator", "pwd": PASSWORD})
out["/app after setup (reload)"] = outcome(again, site, "/app")
out["/app/setup-wizard after setup"] = outcome(again, site, "/app/setup-wizard")
out["setup_complete after"] = setting(again, site, "System Settings", "setup_complete")
for f in ("country", "time_zone", "currency", "language"):
	out[f"System Settings {f}"] = setting(again, site, "System Settings", f)
_, _, payload, _ = call(again, site, "/api/resource/User?" + urllib.parse.urlencode({"fields": json.dumps(["name", "user_type", "enabled"]), "limit_page_length": 0}))
out["users after setup"] = sorted(tuple(u.values()) for u in (payload or {}).get("data", []))
out["guest lists users after"] = message(client(), site, "/api/resource/User")
out["guest opens /app after"] = outcome(client(), site, "/app")
print(json.dumps(out, sort_keys=True))
