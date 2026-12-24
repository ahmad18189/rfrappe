"""Named by the `jinja` hook one object at a time (frappe:frappe/utils/jinja.py:258-260): only Python
functions, under their own __name__, whatever the hook's path says."""
import functools


def one(x=0):
	return f"one {x}"


def _real_name():
	return "under _real_name"


def shout(value):
	return f"{value}!".upper()


def wordcount(value):
	return "hooked wordcount"  # the same name as one of Jinja's own filters: the hook wins


alias = _real_name
part = functools.partial(one, 5)


class Klass:
	pass
