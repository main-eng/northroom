# ADR-0003: No authoring format of our own; agents use their own tools

- Northroom is a workspace. It shows what agents make; it has no timeline, film or layer format.
- **Why:** agents can't use a format they never saw in training. Open tools (Remotion, FFmpeg, HTML)
  improve without us.
- **Rejected:**
  - A folder of timed HTML pages the app plays and exports: only agents taught the format could use
    it.
  - A native layer format: agents write it worse than code.
  - Timeline or keyframe controls: a second way to make the agent's edits.
  - Server rendering: media leaves the computer.
