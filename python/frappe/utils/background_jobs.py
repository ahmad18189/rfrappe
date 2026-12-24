"""`frappe.utils.background_jobs` (frappe:frappe/utils/background_jobs.py). RQ's worker imports
`execute_job`, `run_doc_method` and `truncate_failed_registry` from here by name, so these paths are
part of the payload stock writes. Rust runs each function; `get_queues_timeout` keeps stock's
`@lru_cache` object, and the worker classes subclass RQ's, as stock's do (BOT-03 batches 1b, piece 3).
The scheduler a FrappeWorker starts is not built: its `work()` fails visibly before it takes a job."""

import os
import random
import signal
from functools import lru_cache
from threading import Thread

from rq import Queue, Worker
from rq.defaults import DEFAULT_WORKER_TTL
from rq.job import Job, JobStatus  # noqa: F401  (module names of stock, :21)
from rq.timeouts import JobTimeoutException
from rq.worker import StopRequested, WorkerStatus

import frappe
import frappe.utils.logger
from frappe import _core
from frappe.utils import get_bench_id, get_sites  # noqa: F401
from frappe.utils.caching import site_cache

# background_jobs.py:39-50
RQ_JOB_FAILURE_TTL = 7 * 24 * 60 * 60
RQ_FAILED_JOBS_LIMIT = 1000
RQ_RESULTS_TTL = 10 * 60
RQ_MAX_JOBS = 5000
RQ_MAX_JOBS_JITTER = 50
MAX_QUEUED_JOBS = 500
QUEUE_STARVATION_THRESHOLD = 16

# RQ connection, one per process (background_jobs.py:53).
_redis_queue_conn = None


@lru_cache
def get_queues_timeout() -> dict[str, int]:
	"""background_jobs.py:101-121."""
	return _core.jobs_get_queues_timeout()


def enqueue(*args, **kwargs):
	"""background_jobs.py:124-258."""
	return _core.enqueue(*args, **kwargs)


def enqueue_doc(doctype, name=None, method=None, queue="default", timeout=300, now=False, **kwargs):
	"""background_jobs.py:261-281."""
	return enqueue(
		"frappe.utils.background_jobs.run_doc_method",
		doctype=doctype,
		name=name,
		doc_method=method,
		queue=queue,
		timeout=timeout,
		now=now,
		**kwargs,
	)


def run_doc_method(doctype, name, doc_method, **kwargs):
	"""background_jobs.py:284-285."""
	getattr(frappe.get_doc(doctype, name), doc_method)(**kwargs)


def execute_job(site, method, event, job_name, kwargs, user=None, is_async=True, retry=0):
	return _core.execute_job(site, method, event, job_name, kwargs, user=user, is_async=is_async, retry=retry)


def truncate_failed_registry(job, connection, type, value, traceback):
	return _core.truncate_failed_registry(job, connection, type, value, traceback)


def start_worker(queue=None, quiet=False, burst=False):
	return _core.start_worker(queue, quiet, burst)


class FrappeWorker(Worker):
	"""background_jobs.py:472-489. `start_scheduler` is not built, so `work()` and
	`run_maintenance_tasks()` raise NotImplementedError in the caller, before the thread starts."""

	def work(self, *args, **kwargs):
		if frappe.utils.logger.json_logging:
			raise NotImplementedError("JSON logging of RQ (FRAPPE_LOG_FORMAT) is not implemented in RFrappe yet")
		self.start_frappe_scheduler()
		kwargs["with_scheduler"] = False  # Always disable RQ scheduler
		return super().work(*args, **kwargs)

	def run_maintenance_tasks(self, *args, **kwargs):
		"""Attempt to start a scheduler in case the worker doing scheduling died."""
		self.start_frappe_scheduler()
		return super().run_maintenance_tasks(*args, **kwargs)

	def start_frappe_scheduler(self):
		from frappe.utils.scheduler import start_scheduler

		Thread(target=start_scheduler, daemon=True).start()


class FrappeWorkerNoFork(FrappeWorker):
	"""background_jobs.py:492-521."""

	def __init__(self, *args, **kwargs):
		super().__init__(*args, **kwargs)
		self.push_exc_handler(self.no_fork_exception_handler)

	def work(self, *args, **kwargs):
		kwargs["max_jobs"] = RQ_MAX_JOBS + random.randint(0, RQ_MAX_JOBS_JITTER)
		return super().work(*args, **kwargs)

	def execute_job(self, job: "Job", queue: "Queue"):
		"""Execute job in same thread/process, do not fork()"""
		self.prepare_execution(job)
		self.perform_job(job, queue)
		self.set_state(WorkerStatus.IDLE)

	def no_fork_exception_handler(self, job, exc_type, exc_value, traceback):
		if isinstance(exc_value, JobTimeoutException):
			# This is done to avoid polluting global state from partial executions.
			raise StopRequested

	def get_heartbeat_ttl(self, job: "Job") -> int:
		if job.timeout == -1:
			return DEFAULT_WORKER_TTL
		else:
			return int(job.timeout or DEFAULT_WORKER_TTL) + 60

	def kill_horse(self, sig=signal.SIGKILL):
		# Horse = self when we are not forking
		os.kill(os.getpid(), sig)


def get_jobs(site=None, queue=None, key="method"):
	"""background_jobs.py:594-619."""
	return _core.jobs_get_jobs(site, queue, key)


def get_queue_list(queue_list=None, build_queue_name=False):
	"""background_jobs.py:622-633."""
	return _core.jobs_get_queue_list(queue_list, build_queue_name)


def get_workers(queue=None):
	"""background_jobs.py:636-641."""
	return _core.jobs_get_workers(queue)


def get_running_jobs_in_queue(queue):
	"""background_jobs.py:644-652."""
	return _core.jobs_get_running_jobs_in_queue(queue)


def get_queue_args(job: Job) -> dict:
	"""background_jobs.py:655-660."""
	return _core.jobs_get_queue_args(job)


def get_queue(qtype: str, is_async: bool = True) -> Queue:
	"""background_jobs.py:663-672."""
	return _core.jobs_get_queue(qtype, is_async)


def validate_queue(queue: str, default_queue_list: list | None = None) -> None:
	"""background_jobs.py:675-687."""
	return _core.jobs_validate_queue(queue, default_queue_list)


def get_redis_conn(username=None, password=None):
	"""background_jobs.py:690-733."""
	return _core.jobs_get_redis_conn(username, password)


def get_redis_connection_without_auth():
	"""background_jobs.py:736-741."""
	return _core.jobs_get_redis_connection_without_auth()


def get_queues(connection=None) -> list[Queue]:
	"""background_jobs.py:744-747."""
	return _core.jobs_get_queues(connection)


def generate_qname(qtype: str) -> str:
	"""background_jobs.py:750-757."""
	return _core.jobs_generate_qname(qtype)


def is_queue_accessible(qobj: Queue) -> bool:
	"""background_jobs.py:760-763."""
	return _core.jobs_is_queue_accessible(qobj)


def create_job_id(job_id: str | None = None) -> str:
	"""background_jobs.py:777-789."""
	return _core.jobs_create_job_id(job_id)


def is_job_enqueued(job_id: str) -> bool:
	"""background_jobs.py:792-793."""
	return _core.jobs_is_job_enqueued(job_id)


def get_job_status(job_id: str) -> JobStatus | None:
	"""background_jobs.py:796-799."""
	return _core.jobs_get_job_status(job_id)


def get_job(job_id: str) -> Job | None:
	"""background_jobs.py:802-806."""
	return _core.jobs_get_job(job_id)


def _check_queue_size(q: Queue):
	"""background_jobs.py:845-862."""
	return _core.jobs_check_queue_size(q)


@site_cache(ttl=10 * 60)
def _site_count() -> int:
	"""background_jobs.py:865-867."""
	return len(get_sites())


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.background_jobs.{name} is not implemented in RFrappe yet")
