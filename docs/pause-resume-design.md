# Pause and resume design

## Goal

Pause and resume must preserve verified bytes across an application restart. A UI-only paused state is not sufficient.

## Transfer model

- Keep the existing parallel range strategy for servers that advertise and honor byte ranges.
- Give every transfer a stable work directory beside its destination. Store each segment in a deterministic part file so completed segments survive a pause or process exit.
- Persist a versioned manifest atomically. It records the normalized URL, destination, expected total length, segment boundaries, completed segment lengths, and the server validator.
- Prefer a strong ETag in `If-Range`; otherwise use Last-Modified. If neither validator is available, do not append old partial data to a new response: discard/restart the partial transfer.
- On resume, issue a fresh range probe and compare total length and validator before scheduling missing segments. A changed or inconsistent representation invalidates the old parts.
- Validate every resumed segment's status, Content-Range, validator, and exact byte count before marking it complete.
- Merge only after all segments are verified; sync the merged file, then atomically replace the destination where the platform permits. Remove the manifest and part files only after successful finalization.

## Task lifecycle

`queued -> downloading -> paused -> queued/downloading -> completed`

`downloading -> failed`

A pause request is cooperative: stop scheduling new segments, cancel in-flight HTTP requests, flush and sync completed segment files, then atomically persist the manifest before reporting `paused`. A pause is not a failure and must not remove verified parts.

## Concurrency and synchronization

- Store a per-task control channel/token in manager state, not in the serializable task snapshot.
- Serialize pause/resume transitions per task to prevent two workers from writing the same segment.
- Keep the global semaphore permit while a transfer is actively running; release it after pause and reacquire it on resume.
- Progress is the sum of verified segment bytes plus bytes currently received, never a count that can move backwards without an explicit reset event.

## Recovery

At startup, scan only the application's own manifest namespace. Validate manifest version and paths before exposing recoverable tasks. Never trust a path read from a manifest without confirming it remains within the intended destination/work directory.

## Required tests

- Manifest round-trip and atomic-write behavior.
- Resume rejected when ETag, Last-Modified, total length, or URL changes.
- Exact Content-Range and body-length validation for resumed segments.
- Pause during probe, segment body, and merge.
- Crash/restart recovery with zero, some, and all segments complete.
- Destination replacement and cleanup behavior on Windows.

## Scope boundary

This document is the implementation contract, not a claim that pause/resume is implemented. Until the engine, task commands, frontend controls, and recovery tests are connected, the application must not expose a working pause/resume control.
