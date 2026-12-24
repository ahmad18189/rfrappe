"""The RQ jobs of one site, for the tools that push some and have no worker to run them (stock queues
`delete_dynamic_links` after every delete that commits, frappe:frappe/model/delete_doc.py:542-558): a tool
drops its own at the end, so that the next one finds the queues as this one did."""

import redis


def queued(frappe):
	"""(queue key, job id) of each job of this site that waits on a queue."""
	conn = redis.Redis.from_url(frappe.conf.redis_queue)
	own = f"{frappe.local.site}||".encode()
	return {(q, j) for q in conn.scan_iter("rq:queue:*", _type="list") for j in conn.lrange(q, 0, -1) if j.startswith(own)}


def drop_new(frappe, before):
	"""Take away the jobs that are not in `before`, an earlier answer of `queued`."""
	conn = redis.Redis.from_url(frappe.conf.redis_queue)
	for queue, job in queued(frappe) - before:
		conn.lrem(queue, 0, job)
		conn.delete(b"rq:job:" + job)


if __name__ == "__main__":
	# `python queued_jobs.py SITE...` in the bench's sites folder: drop every job of these sites that waits.
	import sys

	import frappe

	for site in sys.argv[1:]:
		frappe.init(site, force=True)
		drop_new(frappe, set())
