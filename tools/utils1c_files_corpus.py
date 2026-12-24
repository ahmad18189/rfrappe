"""The cases of batch 1c that save or remove a File: `tools/db-diff --corpus utils1c_files_corpus`.

They are part of utils1c_writes_corpus and unchanged. In batch 1c they stopped at the File document, so
`save_file` and `remove_file` were not counted there. Batch 5d built it: 33 of the 36 are the same, three
differ in statements only (docs/catalog/batch-5d-prepared-deviations.txt, 6). The list is kept as it was.
"""

from utils1c_writes_corpus import *  # noqa: F403
from utils1c_writes_corpus import CASES as _WRITING

WAITS_FOR_FILE = (
	"qa1c file get: from disk again",
	"qa1c file save: bank statement import",
	"qa1c file save: bank statement import [warm]",
	"qa1c file save: e-invoice",
	"qa1c file save: by keywords",
	"qa1c file save: public, on a Single",
	"qa1c file save: leaves two files",
	"qa1c file save: rows and comment",
	"qa1c file save: same content again",
	"qa1c file save: same name, other content",
	"qa1c file save: name taken only on the public side",
	"qa1c file save: decode",
	"qa1c file save: names",
	"qa1c file save: long name",
	"qa1c file save: name longer than the column",
	"qa1c file save: no name",
	"qa1c file save: empty and no content",
	"qa1c file save: not attached",
	"qa1c file save: attached to nothing",
	"qa1c file save: folder",
	"qa1c file save: any user",
	"qa1c file save: jpeg loses its EXIF block",
	"qa1c file remove: e-invoice",
	"qa1c file remove: by id only",
	"qa1c file remove: two comments",
	"qa1c file remove: not attached",
	"qa1c file remove: from_delete does nothing",
	"qa1c file remove: permissions follow the document",
	"qa1c file remove: permanently",
	"qa1c file remove: shared content",
	"qa1c sec file names on save",
	"qa1c sec file names of dots",
	"qa1c sec file backslash and NUL",
	"qa1c sec file link in the files folder",
	"qa1c sec file row over another user's private file",
	"qa1c file committed: saved, removed, gone from disk",
)
CASES = [case for case in _WRITING if case[0] in WAITS_FOR_FILE]
assert [case[0] for case in CASES] == sorted(WAITS_FOR_FILE, key=[case[0] for case in _WRITING].index)
