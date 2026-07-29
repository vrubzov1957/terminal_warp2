# Security policy

Report security issues privately to the repository maintainers. Do not include raw commands, history databases, environment values, remote URLs or terminal output in public issues.

Security invariants:

- terminal output is untrusted;
- OSC payloads are capped;
- OSC 52 is policy-gated;
- semantic private markers require the current Nexus session identifier;
- completion candidates are plain text and are never executed by selection;
- filesystem intelligence never evaluates shell expansion or substitutions;
- Git commands use argv without a shell, sanitized environment, disabled credential prompts and timeouts;
- history redaction runs before persistence;
- SQLite files are created in the per-user application data directory;
- shell integration is local, versioned, previewed and only installed after explicit confirmation.

See `docs/SECURITY_PRIVACY.md` for threat boundaries and operational controls.
