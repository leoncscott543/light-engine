"""Validate agent observations against evidence and diff state snapshots.

Standard library only. No IO.
"""

from typing import Any

ALLOWED_STATUSES = frozenset({"completed", "blocked"})
REQUIRED_KEYS = frozenset({"status", "summary", "evidence_quote"})
MAX_SUMMARY_CHARS = 3000
MAX_QUOTE_CHARS = 2000

_MISSING = object()


def _normalize(text: str) -> str:
    """Collapse all whitespace runs to single spaces and strip the ends."""
    return " ".join(text.split())


def _check_text(name: str, value: Any, max_chars: int) -> list[str]:
    """Return errors for a field that must be a nonempty string up to max_chars long."""
    if not isinstance(value, str):
        return [f"{name} must be a string, got {type(value).__name__}"]
    if not value.strip():
        return [f"{name} must be a nonempty string"]
    if len(value) > max_chars:
        return [f"{name} exceeds {max_chars} characters ({len(value)})"]
    return []


def validate_observation(payload: Any, evidence_text: Any) -> list[str]:
    """Validate an observation payload against evidence_text.

    Returns a list of error messages; an empty list means the payload is valid.
    Malformed input never raises, it always produces errors instead.
    A status of "blocked" is reported as an error.
    """
    if not isinstance(payload, dict):
        return [f"payload must be a dict, got {type(payload).__name__}"]

    errors: list[str] = []

    keys = set(payload.keys())
    missing = REQUIRED_KEYS - keys
    unexpected = keys - REQUIRED_KEYS
    if missing:
        errors.append(f"missing keys: {', '.join(sorted(missing))}")
    if unexpected:
        names = sorted(repr(k) for k in unexpected)
        errors.append(f"unexpected keys: {', '.join(names)}")

    if "status" in payload:
        status = payload["status"]
        if isinstance(status, bool) or not isinstance(status, str):
            errors.append(f"status must be a string, got {type(status).__name__}")
        elif status not in ALLOWED_STATUSES:
            errors.append(
                f"status must be one of {sorted(ALLOWED_STATUSES)}, got {status!r}"
            )
        elif status == "blocked":
            errors.append("status is blocked")

    if "summary" in payload:
        errors.extend(_check_text("summary", payload["summary"], MAX_SUMMARY_CHARS))

    if "evidence_quote" in payload:
        quote = payload["evidence_quote"]
        quote_errors = _check_text("evidence_quote", quote, MAX_QUOTE_CHARS)
        errors.extend(quote_errors)
        if not quote_errors:
            if not isinstance(evidence_text, str):
                errors.append(
                    "evidence_text must be a string, got "
                    f"{type(evidence_text).__name__}"
                )
            elif _normalize(quote) not in _normalize(evidence_text):
                errors.append("evidence_quote not found in evidence_text")

    return errors


def changed_paths(before: dict, after: dict) -> list[str]:
    """Return sorted keys whose values differ between before and after.

    Added and removed keys count as changed, even when the value is None.
    Raises TypeError if either input is not a dict.
    """
    if not isinstance(before, dict) or not isinstance(after, dict):
        raise TypeError("before and after must be dicts")

    changed = []
    for key in before.keys() | after.keys():
        old = before.get(key, _MISSING)
        new = after.get(key, _MISSING)
        if old is new:
            continue
        if old is _MISSING or new is _MISSING or old != new:
            changed.append(key)
    return sorted(changed)
