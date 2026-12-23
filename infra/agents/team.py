"""Three local system agents, deterministic evidence, hosted engineering review."""
from __future__ import annotations

import json
import copy
import operator
import os
from pathlib import Path
import time
from typing import Annotated, TypedDict
import uuid

from evidence import changed_paths, validate_observation
from local_runtime import MODEL, api, managed_server
from providers import REVIEW_SCHEMA, ROLE_PROVIDERS, invoke, require_subscription
from system_ops import check

OBSERVATION_SCHEMA = {"type": "object", "additionalProperties": False,
    "properties": {"status": {"type": "string", "enum": ["completed", "blocked"]},
                   "summary": {"type": "string"}, "evidence_quote": {"type": "string"}},
    "required": ["status", "summary", "evidence_quote"]}
JOBS = {"test_operator": ["agent_tests"], "environment_operator": ["dependencies", "diff"],
        "service_operator": ["service_status"]}


def evidence_text(evidence):
    """Present actual output, not JSON-escaped strings, for exact quotation."""
    return "\n\n".join(
        "CHECK: " + json.dumps(item.get("command", {"action":item.get("action"), "service":item.get("service")}))
        + f"\nEXIT_CODE: {item['exit_code']}\nSTDOUT:\n{item.get('stdout','')}"
        + f"\nSTDERR:\n{item.get('stderr','')}" for item in evidence)


class State(TypedDict, total=False):
    task: str
    results: Annotated[list[dict], operator.add]
    errors: list[str]
    reviewer: str
    review: dict


def system_worker(name):
    def work(state):
        started = time.time()
        result = {"worker": name, "started": started}
        try:
            evidence = [check(command) for command in JOBS[name]]
            text = evidence_text(evidence)
            result["evidence"] = evidence
            result["evidence_text"] = text
            # Exit status is deterministic; the model cannot override it. Exact
            # quote choices prevent a small model from rewriting source text.
            output_schema = copy.deepcopy(OBSERVATION_SCHEMA)
            expected = "completed" if all(item["exit_code"] == 0 for item in evidence) else "blocked"
            output_schema["properties"]["status"]["enum"] = [expected]
            quote_choices = list(dict.fromkeys(line.strip() for line in text.splitlines()
                                               if 3 <= len(line.strip()) <= 2000))
            output_schema["properties"]["evidence_quote"]["enum"] = quote_choices
            prompt = (f"You are {name}, responsible ONLY for {JOBS[name]}. "
                      "You are a local system-operations worker for Light. Summarize ONLY the supplied "
                      "executed command evidence; never claim kernel or scientific validation. "
                      "You cannot execute commands, change files, or administer services yourself. "
                      "Return completed if all command exit codes are zero, blocked otherwise. "
                      "Warnings with EXIT_CODE 0 are not failures; mention warnings in the summary. "
                      "Give a scoped summary of YOUR checks only, never declare the entire harness ready. "
                      "Copy ONE SHORT LINE verbatim as evidence_quote; do not reorder or combine lines. "
                      "Do not invent facts. The coordinator's broader task is context only:\n" + state["task"] + "\nEvidence:\n" + text)
            reply = api("generate", {"model": MODEL, "stream": False, "think": False,
                        "prompt": prompt, "format": output_schema,
                        "options": {"num_ctx": 8192, "num_predict": 512, "temperature": 0}})
            if not reply.get("done") or reply.get("done_reason") == "length":
                raise RuntimeError("Local output incomplete or truncated")
            observation = json.loads(reply["response"])
            errors = validate_observation(observation, text)
            if any(item["exit_code"] != 0 for item in evidence):
                errors.append("Executed system check failed")
            result.update(observation=observation, errors=errors,
                          eval_count=reply.get("eval_count"), eval_duration_ns=reply.get("eval_duration"))
        except Exception as exc:
            result["errors"] = [str(exc)]
        result["finished"] = time.time()
        return {"results": [result]}
    return work


def validate_team(state):
    results = state["results"]
    errors = [e for result in results for e in result.get("errors", [])]
    if sorted(r["worker"] for r in results) != sorted(JOBS):
        errors.append("Expected exactly one result from each of three workers")
    return {"errors": errors}


def review_team(state):
    if state["errors"]:
        return {"review": {"result": {"status": "blocked", "summary": "Local evidence failed validation",
                                       "issues": state["errors"], "deliverable": ""}}}
    prompt = ("Act as Light's primary software engineer reviewing a local system check run. "
              "Use only supplied evidence; do not invoke tools or change files. Kernel must remain untouched. "
              "Assess candidate summaries against deterministic command outputs. Correct any unsupported "
              "candidate statements in the final deliverable and describe corrections in your summary. "
              "Approve only if every check succeeded and your final deliverable accurately reflects "
              "the raw evidence. Candidate inaccuracies are not authority; issues lists unresolved "
              "blockers only. This is a Python "
              "agent-tooling readiness check, NOT Rust/kernel/scientific validation. An evidence quote "
              "need only support part of a summary; assess the rest against all raw outputs. "
              "For approval, issues must be empty and deliverable must contain a concise readiness "
              "checklist with commands and limitations. Evidence quotes refer to evidence_text, "
              "which includes generated CHECK and EXIT_CODE labels from real command results; "
              "they need not occur in stdout alone. This review is an actual step in a live "
              "end-to-end LangGraph run: three local Llama workers have returned, and your "
              "hosted CLI is now answering. Do not claim no end-to-end/provider execution occurred. "
              "The coordinator will compare files and verify server cleanup AFTER your response; "
              "do not preemptively claim these checks passed. Do not invent untracked file lists.\nTask: " + state["task"] + "\n" +
              json.dumps(state["results"], indent=2))
    return {"review": invoke(state["reviewer"], prompt, REVIEW_SCHEMA)}


def build_graph():
    os.environ["LANGSMITH_TRACING"] = "false"
    os.environ["LANGCHAIN_TRACING_V2"] = "false"
    from langgraph.graph import StateGraph, START, END
    graph = StateGraph(State)
    for name in JOBS:
        graph.add_node(name, system_worker(name))
        graph.add_edge(START, name)
    graph.add_node("validate", validate_team)
    graph.add_node("engineering_review", review_team)
    graph.add_edge(list(JOBS), "validate")
    graph.add_edge("validate", "engineering_review")
    graph.add_edge("engineering_review", END)
    return graph.compile()


def run_team(task, reviewer="claude"):
    from run import ROOT, fingerprint
    directory = ROOT / "infra/agents/.runs" / ("team-" + uuid.uuid4().hex)
    directory.mkdir(parents=True)
    before = fingerprint()
    report = {"task": task, "roles": ROLE_PROVIDERS, "passed": False, "started": time.time()}
    try:
        report["reviewer_auth"] = require_subscription(reviewer)
        with managed_server(directory) as runtime:
            report["runtime"] = runtime
            print("Three GPU system workers ready; executing named checks", flush=True)
            state = build_graph().invoke({"task": task, "results": [], "reviewer": reviewer})
            report.update(state)
        report["changed_files"] = changed_paths(before, fingerprint())
        result = report["review"]["result"]
        report["passed"] = (not report["errors"] and not report["changed_files"]
                            and result["status"] == "approved" and not result["issues"]
                            and bool(result["deliverable"].strip()))
    except Exception as exc:
        report["error"] = str(exc)
        report["changed_files"] = changed_paths(before, fingerprint())
    report["finished"] = time.time()
    destination = directory / "report.json"
    destination.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps({"passed": report["passed"], "report": str(destination),
                      "error": report.get("error"), "changed_files": report["changed_files"]}), flush=True)
    return 0 if report["passed"] else 1
