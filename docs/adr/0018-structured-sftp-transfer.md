# ADR-0018: Structured SFTP for remote files and Smart Transfer

## Status

Accepted.

## Context

Parsing remote `ls` output is not a safe filesystem API. File names can contain whitespace and control bytes, output varies by locale, metadata is incomplete, and shell quoting creates injection risk. Running `scp` as an opaque process also gives insufficient control over directory listing, progress, cancellation and partial-file handling.

## Decision

The UI name **Smart Transfer** is backed by an SFTP v3 adapter opened through the existing OpenSSH master connection.

The adapter:

- exchanges framed SFTP packets over `ssh -s <target> sftp`;
- exposes typed directory entries and metadata;
- never sends remote paths through a shell command;
- validates paths before operations;
- uploads to a transfer-specific remote `.nexus-part-*` file and renames only after success;
- downloads to a local hidden part file and atomically renames after success;
- handles conflict policy explicitly; `Ask` never overwrites;
- does not claim resumability until size/content validation is implemented;
- reports progress through bounded latest-state events;
- supports cancellation and global/per-host concurrency limits.

## Consequences

Remote file operations are independent of terminal parsing and locale. Partial files cannot be reported as completed. Unsupported or unsafe conflict modes fail explicitly rather than silently overwriting data.
