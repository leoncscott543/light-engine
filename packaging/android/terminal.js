const viewport = document.querySelector('#terminal');
const restart = document.querySelector('#restart');
const failure = document.querySelector('#failure');
const terminal = new Terminal({
    allowTransparency: false,
    cursorBlink: false,
    fontFamily: 'monospace',
    screenReaderMode: true,
    scrollback: 0,
    theme: { background: '#080a0c', foreground: '#eef1f4' },
    linkHandler: { activate() {} },
});
const fit = new FitAddon.FitAddon();
terminal.loadAddon(fit);
terminal.open(viewport);
function hideKeyboard() {
    terminal.textarea.readOnly = true;
    terminal.textarea.setAttribute('inputmode', 'none');
}
hideKeyboard();
terminal.textarea.addEventListener('blur', hideKeyboard);
document.querySelector('#keyboard').addEventListener('click', () => {
    terminal.textarea.blur();
    terminal.textarea.readOnly = false;
    terminal.textarea.setAttribute('inputmode', 'text');
    terminal.focus();
});

function resize() {
    const columnSize = viewport.clientWidth / (76 * 0.63);
    const rowSize = viewport.clientHeight / (23 * 1.2);
    terminal.options.fontSize = Math.max(7, Math.min(17, Math.floor(columnSize), Math.floor(rowSize)));
    fit.fit();
}

function launch() {
    restart.hidden = true;
    failure.hidden = true;
    terminal.reset();
    resize();
    LightTerminal.start(terminal.cols, terminal.rows);
}

window.receive = encoded => {
    const bytes = Uint8Array.from(atob(encoded), value => value.charCodeAt(0));
    terminal.write(bytes);
};

window.exited = status => {
    restart.hidden = false;
    if (status) {
        failure.textContent = `Light exited with status ${status}.`;
        failure.hidden = false;
    }
};

const controlKeys = {
    left: '\x1b[D', right: '\x1b[C', up: '\x1b[A', down: '\x1b[B',
    enter: '\r', space: ' ', tab: '\t',
};

for (const button of document.querySelectorAll('[data-key]')) {
    button.addEventListener('click', () => {
        const key = button.dataset.key;
        LightTerminal.write(controlKeys[key] || key);
    });
}

terminal.onData(data => LightTerminal.write(data));
terminal.onResize(({ cols, rows }) => LightTerminal.setSize(cols, rows));
window.addEventListener('resize', resize);
if ('ResizeObserver' in window) new ResizeObserver(resize).observe(viewport);
restart.addEventListener('click', launch);
launch();
