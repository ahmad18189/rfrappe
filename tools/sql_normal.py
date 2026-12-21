"""What the clock and random names put in statements and values, normalised the same way for
tools/db-diff (docs_corpus), tools/m5-lifecycle and tools/p3-serve.

normalise(text) replaces, in one unit (a case or a step):
  - every timestamp 'YYYY-MM-DD HH:MM:SS[.ffffff]' with <ts>;
  - every quoted ten-character base32hex string (make_autoname("hash")), except a few English
    words (_WORDS) and JSON keys, with <hash-1>, <hash-2>, ... in order of first appearance, so
    the same name keeps its number within the unit.
Nothing else is changed.
"""

import re

_TS = re.compile(r"\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}(?:\.\d{1,6})?")
_HASH = re.compile(r"(?<=['\"])[0-9a-v]{10}(?=\\*['\"](?!:))")  # quotes may be escaped (JSON in JSON)
# Quoted ten-letter words that are not names (a JSON key is followed by ":").
_WORDS = {"statements", "permission", "submission", "connection", "attachment", "allocation", "assignment"}


def normalise(text):
	text = _TS.sub("<ts>", text)
	seen = {}

	def name(m):
		if m.group(0) in _WORDS:
			return m.group(0)
		return seen.setdefault(m.group(0), f"<hash-{len(seen) + 1}>")

	return _HASH.sub(name, text)
