# M3.2: the prototype on mysqlclient

Frappe 16 talks to MariaDB through mysqlclient (`MySQLdb`) unless a site sets
`use_mysqlclient: 0`; the PyMySQL path is deprecated (`frappe:frappe/database/__init__.py:78-93`).
The prototype of decision 0001 was built and measured on PyMySQL only. This redoes it on
mysqlclient, as the decision's correction of 2026-12-15 requires. Run on 19 Dec 2026, Linux arm64,
CPython 3.14.11, MariaDB 11.8.9, mysqlclient 2.2.7, PyMySQL 1.1.2.

## What changed in the prototype

- `frappe.connect()` picks the driver as stock does: mysqlclient unless `use_mysqlclient: 0`. Each
  driver gets the connection settings and the conversions of the stock class
  (`frappe:frappe/database/mariadb/mysqlclient.py:129-165,198-206`,
  `frappe:frappe/database/mariadb/database.py:132-177`) that these cases reach: decimals as float,
  dicts refused as parameters, utf8mb4, no `LOCAL INFILE`, no multi-statements.
- The Rust core no longer names a driver. It reads `IntegrityError` from the connection it holds
  (both drivers expose it there) to turn MariaDB error 1062 into `frappe.DuplicateEntryError`.
- Every probe runs once per driver.

## Results

| Check | Result |
| --- | --- |
| Prototype probes (`tools/proto-test`) | 25 passed: 12 on each driver, plus the import probe ([probes.txt](probes.txt)) |
| Same queries through stock `frappe.db.sql` and the prototype, on mysqlclient | **28 of 28 the same** |
| The same, both on PyMySQL | **28 of 28 the same** (the first run differed in one case, decimals; fixed by copying stock's conversion) |

The 28 cases ([tools/m32-driver-cases.py](../../tools/m32-driver-cases.py)) compare the returned
values with their Python types, or the exception's class and MariaDB code: integers, decimals,
datetime with and without fractions, date, time (timedelta), null and empty, Arabic text, binary,
JSON, double, bigint, booleans, text, number, `None` and tuple (`IN`) parameters, `%` with and
without parameters, a dict parameter (refused), an empty result, a syntax error, an unknown table,
and a temporary table with a duplicate key. Stock ran on the trace site of the second baseline
bench; the stock class in each run is recorded in [summary.txt](summary.txt)
(`mysqlclient.MariaDBDatabase` over `MySQLdb`, then `database.MariaDBDatabase` over `pymysql`).
The site's config was restored after the PyMySQL run.

Boundary cost ([tools/m32-cost.py](../../tools/m32-cost.py)), 3,000 calls, median of 5 rounds, two
runs, microseconds per call, indicative only:

| Operation | mysqlclient raw | mysqlclient through Rust | PyMySQL raw | PyMySQL through Rust |
| --- | --- | --- | --- | --- |
| `select 1` | 82, 82 | 91, 100 | 102, 97 | 105, 106 |
| insert (through Rust: a full document insert) | 86, 95 | 102, 103 | 121, 100 | 107, 112 |

On mysqlclient the Rust boundary adds about 10 to 20 microseconds a call, the same order as the
PyMySQL figures of decision 0001 (17 microseconds). mysqlclient itself is the faster driver.

## Limits

- Driver-level only. The cases go through `frappe.db.sql`; the stock `Database` does much more
  above the driver (query processing, `get_value`, the query builder) that the prototype does not
  have. This shows the driver choice and its conversions match, not that the database layer does.
- Fork behaviour is shown by the prototype's own probe on each driver, not compared with stock.
- One run of the comparison, two of the cost; one machine, arm64.
