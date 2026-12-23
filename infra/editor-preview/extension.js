const { randomUUID } = require('node:crypto');
const fs = require('node:fs/promises');
const path = require('node:path');
const vscode = require('vscode');

const titlePath = ['apps', 'tui', 'presentation', 'title.txt'];
const previewPath = ['target', 'simtui-dev'];
const heartbeatMs = 500;
let shutdown;

function readTitle(document) {
    if (!document.isDirty) return undefined;
    const title = document.getText().trim();
    if (!title || [...title].length > 24 || /\p{Cc}/u.test(title)) return undefined;
    return title;
}

async function removeFile(filename) {
    try {
        await fs.unlink(filename);
    } catch (error) {
        if (error.code !== 'ENOENT') throw error;
    }
}

async function publish(entry, title) {
    if (title === undefined) {
        if (entry.published) await removeFile(entry.preview);
        entry.published = false;
        return;
    }

    await fs.mkdir(entry.directory, { recursive: true });
    try {
        await fs.writeFile(entry.staging, title, { encoding: 'utf8', flag: 'wx' });
        await fs.rename(entry.staging, entry.preview);
        entry.published = true;
    } catch (error) {
        await removeFile(entry.staging);
        throw error;
    }
}

function activate(context) {
    const entries = new Map();

    function queue(entry, title) {
        entry.title = title;
        entry.pending = true;
        if (entry.flushing) return;

        entry.flushing = (async () => {
            while (entry.pending) {
                entry.pending = false;
                try {
                    await publish(entry, entry.title);
                    entry.failed = false;
                } catch (error) {
                    if (!entry.failed) console.warn('Light title preview update failed', error);
                    entry.failed = true;
                }
            }
        })().finally(() => {
            entry.flushing = undefined;
            if (entry.pending) queue(entry, entry.title);
            else if (entry.title === undefined && !entry.published) entries.delete(entry.key);
        });
    }

    function update(document, clear = false) {
        const folder = vscode.workspace.getWorkspaceFolder(document.uri);
        if (!folder) return;

        const key = document.uri.toString();
        if (vscode.Uri.joinPath(folder.uri, ...titlePath).toString() !== key) return;

        const title = clear ? undefined : readTitle(document);
        let entry = entries.get(key);
        if (!entry) {
            if (title === undefined) return;
            const directory = path.join(folder.uri.fsPath, ...previewPath);
            entry = {
                key,
                directory,
                preview: path.join(directory, 'preview-title.txt'),
                staging: path.join(directory, `.preview-title-${randomUUID()}.tmp`)
            };
            entries.set(key, entry);
        }
        queue(entry, title);
    }

    const heartbeat = setInterval(() => {
        for (const entry of entries.values()) queue(entry, entry.title);
    }, heartbeatMs);
    context.subscriptions.push(
        { dispose: () => clearInterval(heartbeat) },
        vscode.workspace.onDidChangeTextDocument(({ document }) => update(document)),
        vscode.workspace.onDidOpenTextDocument((document) => update(document)),
        vscode.workspace.onDidSaveTextDocument((document) => update(document, true)),
        vscode.workspace.onDidCloseTextDocument((document) => update(document, true))
    );
    for (const document of vscode.workspace.textDocuments) update(document);

    shutdown = async () => {
        clearInterval(heartbeat);
        const pending = [...entries.values()].map((entry) => {
            queue(entry, undefined);
            return entry.flushing;
        });
        await Promise.all(pending);
    };
}

function deactivate() {
    return shutdown?.();
}

module.exports = { activate, deactivate };
