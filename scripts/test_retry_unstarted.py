#!/usr/bin/env python3
"""Tests for retry_unstarted.py. Run: python scripts/test_retry_unstarted.py"""

import sys
import unittest

sys.dont_write_bytecode = True  # importing the script must not leave a cache folder in the repository

from retry_unstarted import MAX_ATTEMPTS, decide  # noqa: E402

NO_MACHINE = "The job was not acquired by Runner of type hosted even after multiple attempts"


def job(id, conclusion):
    return {"id": id, "name": f"job{id}", "conclusion": conclusion}


def run(number=10, attempt=1, event="schedule"):
    return {"run_number": number, "run_attempt": attempt, "event": event}


class Decide(unittest.TestCase):
    def check(self, expected, *args):
        again, why = decide(*args)
        self.assertEqual(again, expected, why)

    def test_a_job_that_never_started_is_run_again(self):
        jobs = [job(1, "success"), job(2, "cancelled"), job(3, "skipped")]
        self.check(True, run(), jobs, {2: ["longer queue times", NO_MACHINE]}, [run()])

    def test_a_real_failure_is_never_run_again(self):
        jobs = [job(1, "failure"), job(2, "cancelled")]
        self.check(False, run(), jobs, {2: [NO_MACHINE]}, [])

    def test_a_job_cancelled_for_another_reason_is_left_alone(self):
        self.check(False, run(), [job(1, "cancelled")], {1: ["Canceling since a higher priority request exists"]}, [])

    def test_it_gives_up_after_the_last_attempt(self):
        jobs, notes = [job(1, "cancelled")], {1: [NO_MACHINE]}
        self.check(True, run(attempt=MAX_ATTEMPTS - 1), jobs, notes, [])
        self.check(False, run(attempt=MAX_ATTEMPTS), jobs, notes, [])

    def test_a_newer_run_in_the_same_group_wins(self):
        jobs, notes = [job(1, "cancelled")], {1: [NO_MACHINE]}
        self.check(False, run(10), jobs, notes, [run(11, event="push")])
        self.check(True, run(10), jobs, notes, [run(9), run(11, event="pull_request")])
        self.check(False, run(10, event="pull_request"), jobs, notes, [run(11, event="pull_request")])


if __name__ == "__main__":
    unittest.main()
