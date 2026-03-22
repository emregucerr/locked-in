# Glossary

- **Context / ActivityContext**
  - A point-in-time snapshot of the frontmost app/window.
- **Screenshot event**
  - Metadata describing a screenshot capture; blob is stored separately on disk.
- **Typing segment**
  - A click-delimited window of “typing activity” that accumulates `key_count`.
- **Key event**
  - A single key press associated with a typing segment.
- **Supervisor**
  - Orchestrator that runs screenshot/input/retention loops and exposes pause/resume/status.
- **EventSink**
  - Trait for persistence. Current implementation is SQLite + filesystem.
- **Dead letter**
  - A record of a payload that failed to persist plus the error string.
- **Secure input**
  - macOS mechanism to prevent keylogging in sensitive fields; modeled by redacting key text.
- **Log ingest job**
  - Backend job tracking lifecycle of an uploaded collector payload until a summary is stored.
