# ADR 0087: Show a missing final newline in words on the line

## Status

Accepted (2027-01-03)

## Context

ADR 0029 shows line-ending changes with a mark at the line end. When the
final newline was lost or gained, the before and after lines had the same
text, so their direction was unclear. In an uncommitted change, the file also
carried the "Line endings only" label.

## Decision

- Keep git's `\ No newline at end of file` marker on the server.
- Write the words in the page's language: 「ファイル末尾に改行なし」 in
  Japanese and 'no newline at end of file' in English, at the end of a
  removed or added line without a final newline. Write nothing when both
  paired lines have none or on unchanged lines. Show it for an added or
  removed file too.
- The words are not part of the line. Do not count or copy them.
- Use words because readers know no symbol for this, unlike LF and CRLF.
- Do not apply the "Line endings only" label because this is not a
  line-ending-only change, including when the line endings also changed.
- This adds to ADR 0029; it does not replace it.

## Consequences

The diff shows whether the final newline is missing and which side
lacks it, while the line-ending label names only line-ending changes.
