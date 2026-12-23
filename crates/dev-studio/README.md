# Light development studio

Start the existing supervisor and open the studio in another terminal from the
workspace root.

```sh
cargo run --locked -p light_tui --bin light-dev
cargo run --locked -p light_dev_studio --bin light-studio
```

The studio reads `target/simtui-dev/studio.json`. Pass `--dir <path>` to select
another supervisor directory. The studio is a native terminal app. iOS and web
hosts do not load its terminal dependencies.

- **A** toggles auto-build. The button shows the requested mode until the
  supervisor publishes the new value.
- **B** requests a manual build. You can also click either button.
- **Up/Down** or the mouse wheel scrolls the build output. **End** returns to its
  latest lines.
- **Q** closes this studio process.

The history chart plots elapsed build durations. The latest duration and
supervisor uptime are shown separately. When the compiled generation exceeds
the active UI generation, the studio shows both. A successful compile alone
does not establish that the replacement is active.

The version-1 status file contains the build phase, auto-build flag, UI
generation, optional compiled generation, backend endpoint, uptime, latest
duration, changed paths, bounded build history, and log tail. The studio
writes only `studio-auto` and `studio-build` control files in the selected
directory. The supervisor owns build execution and status publication.
