#!/usr/bin/env python3
"""Runs a workflow run's jobs again when GitHub never gave them a machine (D-102).

GitHub cancels a job that no hosted machine picks up within 15 minutes, which marks the whole run as failed although
nothing ran. `.github/workflows/retry.yml` calls this after such a run. It only acts when an unstarted job is the only
problem: a job that ran and failed is a real result and is never run again.

    python scripts/retry_unstarted.py RUN_ID [--dry-run]

Needs the `gh` command line tool, GH_REPO (owner/name) and, to run jobs again, a token with `actions: write`.
"""

import argparse
import json
import os
import subprocess
import sys

NOT_ACQUIRED = "was not acquired by Runner"
# A release tag needs several macOS jobs one after another, and each can wait more than once (m2.8 took six attempts).
MAX_ATTEMPTS = 10


def decide(run, jobs, messages, runs):
    """Whether to run the jobs again, and why. `messages` maps a job id to its annotation messages; `runs` are the
    workflow's runs on the same branch."""
    failed = [j["name"] for j in jobs if j["conclusion"] not in ("success", "skipped", "neutral", "cancelled")]
    if failed:
        return False, "these jobs ran and failed: " + ", ".join(failed)
    unstarted = [
        j["name"]
        for j in jobs
        if j["conclusion"] == "cancelled" and any(NOT_ACQUIRED in m for m in messages.get(j["id"], []))
    ]
    if not unstarted:
        return False, "every job got a machine"
    if run["run_attempt"] >= MAX_ATTEMPTS:
        return False, f"still no machine after {run['run_attempt']} attempts for: " + ", ".join(unstarted)
    # Pull requests have a concurrency group of their own; every other event on a branch or tag shares one. Running an
    # older run again would cancel the newer one.
    group = run["event"] == "pull_request"
    if any(r["run_number"] > run["run_number"] and (r["event"] == "pull_request") == group for r in runs):
        return False, "a newer run of this branch exists"
    return True, "no machine picked up: " + ", ".join(unstarted)


def api(path, *args):
    out = subprocess.run(["gh", "api", path, *args], check=True, capture_output=True, text=True).stdout
    return json.loads(out) if out.strip() else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("run_id", type=int)
    parser.add_argument("--dry-run", action="store_true", help="say what would happen, change nothing")
    args = parser.parse_args()
    base = f"repos/{os.environ['GH_REPO']}"

    run = api(f"{base}/actions/runs/{args.run_id}")
    if run["status"] != "completed":
        print(f"run {args.run_id}: left alone, it is running again already")
        return
    jobs = api(f"{base}/actions/runs/{args.run_id}/jobs?filter=latest&per_page=100")["jobs"]
    messages = {
        j["id"]: [a["message"] for a in api(f"{base}/check-runs/{j['id']}/annotations")]
        for j in jobs
        if j["conclusion"] == "cancelled"
    }
    query = ["-X", "GET", "-f", f"branch={run['head_branch']}", "-F", "per_page=50"]
    runs = api(f"{base}/actions/workflows/{run['workflow_id']}/runs", *query)["workflow_runs"]

    again, why = decide(run, jobs, messages, runs)
    print(f"run {args.run_id}, attempt {run['run_attempt']}: {'run again' if again else 'left alone'}, {why}")
    if again and not args.dry_run:
        api(f"{base}/actions/runs/{args.run_id}/rerun-failed-jobs", "-X", "POST")


if __name__ == "__main__":
    sys.exit(main())
