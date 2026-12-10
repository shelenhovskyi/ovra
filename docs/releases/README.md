# Release notes

One file per version, `<version>.md` (for example `0.3.0.md` or
`0.3.0-beta.1.md`), written before its tag is pushed. The release job
(`.github/workflows/release.yml`) refuses a tag without one; the text
becomes the GitHub release's notes and Ovra's "What's new"
(`docs/specs/updates.md`). Short Markdown, in the person's words: what
changed for them, not how.
