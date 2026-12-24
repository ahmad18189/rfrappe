"""The writing half of tools/utils1c_corpus.py: its LIFECYCLE and ALSO_WRITE cases, with those that
commit at the end. `tools/db-diff --corpus utils1c_writes_corpus`, after the reading half and never while
anybody else measures on the same sites. db-diff ends the run by comparing both sites with what they held before (STATE_CHECK)."""

from utils1c_corpus import *  # noqa: F403
from utils1c_corpus import WRITING as CASES  # noqa: F401
