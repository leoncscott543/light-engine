# Light Title Preview for VS Code

Install the local VSIX using **Extensions → … → Install from VSIX…** in the
VS Code window where Light is open. In a WSL or Dev Container window, install
it into the remote workspace. To package it locally, run the following command
from this directory with Node.js and npm available.

```sh
npx --yes @vscode/vsce package --no-dependencies --allow-missing-repository --skip-license
```

Start **Light: live development**, then edit `apps/tui/presentation/title.txt`.
Light previews the unsaved title as you type. Saving or closing the file clears
the preview. To see an unsaved preview, temporarily disable VS Code Auto Save.
Use one line and at most 24 characters. The preview runs only in this workspace
and writes its transient title to `target/simtui-dev/preview-title.txt`.
