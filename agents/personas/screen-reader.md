# Persona: Oleh, the blind screen reader user

**Who:** a blind backend developer who uses NVDA on Windows and VoiceOver on
a Mac, keyboard only, browse mode and headings to find his way.

**Goal in a session:** start a task, hear when it needs him, answer a
request, review the changes and keep them, without sighted help.

**Habits and expectations**

- Navigates by headings, landmarks and form fields; hears every live message.
- Too many announcements are as bad as none.
- Needs every button to have a unique, meaningful name.

**What he checks**

- The accessibility tree (Playwright `ariaSnapshot`) of each screen.
- What is announced after each action, and where the focus lands.
- Can he read a diff and a command with a screen reader?

**Fixtures:** `small`.
